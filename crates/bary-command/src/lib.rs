//! Deterministic, transactional Command Bus with atomic batch rollback,
//! Undo/Redo history, named checkpoints, and `.barys` project persistence.
//!
//! Both the interactive desktop UI and the native MCP AI server mutate scene state
//! exclusively through `CommandEngine`.

#[cfg(feature = "full")]
mod batch_alias;
#[cfg(feature = "full")]
mod snapshot_pool;

#[cfg(feature = "full")]
pub use batch_alias::BatchJsonOutcome;
#[cfg(feature = "full")]
pub use snapshot_pool::HistoryPoolStats;

#[cfg(not(feature = "full"))]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryPoolStats {
    pub undo_entries: usize,
    pub redo_entries: usize,
    pub named_snapshots: usize,
    pub unique_pooled_meshes: usize,
    pub total_mesh_references: usize,
    pub unique_pooled_textures: usize,
    pub total_texture_references: usize,
    pub estimated_raw_bytes: usize,
    pub estimated_deduplicated_bytes: usize,
}

#[cfg(not(feature = "full"))]
#[derive(Default)]
struct AssetPool {
    _private: (),
}

#[cfg(not(feature = "full"))]
impl AssetPool {
    fn sweep_dead(&mut self) {}
}

#[cfg(not(feature = "full"))]
#[derive(Clone)]
struct CompactSceneSnapshot(Scene);

#[cfg(not(feature = "full"))]
impl CompactSceneSnapshot {
    fn capture(scene: &Scene, _pool: &mut AssetPool) -> Self {
        Self(scene.clone())
    }
    fn restore(&self) -> Scene {
        self.0.clone()
    }
}

#[cfg(not(feature = "full"))]
fn compute_pool_stats<'a>(
    undo_entries: usize,
    redo_entries: usize,
    named_snapshots: usize,
    _snaps: impl Iterator<Item = &'a CompactSceneSnapshot>,
) -> HistoryPoolStats {
    HistoryPoolStats {
        undo_entries,
        redo_entries,
        named_snapshots,
        ..Default::default()
    }
}

#[cfg(not(feature = "full"))]
fn serialize_compact_barys(_scene: &Scene) -> Result<Vec<u8>, CommandError> {
    Err(CommandError::Io(std::io::Error::other(
        "saving .barys project files requires `bary` or `bary-pro` (`full` feature)",
    )))
}

#[cfg(not(feature = "full"))]
fn deserialize_barys(_raw: &[u8]) -> Result<Scene, CommandError> {
    Err(CommandError::Io(std::io::Error::other(
        "loading .barys project files requires `bary` or `bary-pro` (`full` feature)",
    )))
}

#[cfg(feature = "full")]
use bary_geo::{ClothState, apply_sculpt_stroke};
use bary_geo::{
    BooleanOp, CinemaAssetSpec, GeoNodeGraph, HalfEdgeMesh, PrimitiveSpec, RigidBodyState,
    SculptStroke, TriMesh, csg_boolean,
};
use bary_math::{Aabb, Transform, Vec3};
#[cfg(feature = "full")]
use bary_scene::{Camera, SkeletonRig};
use bary_scene::{
    CameraId, Entity, EntityId, InterpolationMode, Keyframe, Light, LightId, LightKind,
    MaterialId, MeshId, PbrMaterial, ProceduralSurface, Scene, SceneError, ShaderNodeGraph,
    SkyModel, SpatialRelation, ToneMapper, TrackTarget,
};
#[cfg(feature = "full")]
use batch_alias::{AliasBinding, parse_and_resolve_batch_item};
use serde::{Deserialize, Serialize};
#[cfg(feature = "full")]
use snapshot_pool::{
    AssetPool, CompactSceneSnapshot, compute_pool_stats, deserialize_barys,
    serialize_compact_barys,
};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CommandError {
    #[error("scene error: {0}")]
    Scene(#[from] SceneError),
    #[error("batch failed at step {step}: {message}")]
    BatchFailed { step: usize, message: String },
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
    #[error("snapshot '{0}' not found")]
    SnapshotNotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandSource {
    Ui,
    Mcp,
    Script,
    System,
}

/// Every state mutation in Bary Studio is represented as a serializable deterministic `Command`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    CreatePrimitive {
        name: String,
        primitive: PrimitiveSpec,
        #[serde(default)]
        translation: [f32; 3],
        #[serde(default)]
        rotation_deg: [f32; 3],
        #[serde(default = "default_scale")]
        scale: [f32; 3],
        #[serde(default)]
        material_id: Option<MaterialId>,
        #[serde(default)]
        parent: Option<EntityId>,
        #[serde(default)]
        tags: Vec<String>,
        #[serde(default)]
        metadata: serde_json::Value,
    },
    TransformEntity {
        entity_id: EntityId,
        #[serde(default)]
        translation: Option<[f32; 3]>,
        #[serde(default)]
        rotation_deg: Option<[f32; 3]>,
        #[serde(default)]
        scale: Option<[f32; 3]>,
        #[serde(default)]
        relative: bool,
    },
    DuplicateEntity {
        entity_id: EntityId,
        #[serde(default)]
        new_name: Option<String>,
        #[serde(default)]
        offset: [f32; 3],
    },
    DeleteEntity {
        entity_id: EntityId,
        #[serde(default = "default_true")]
        recursive: bool,
    },
    RenameEntity {
        entity_id: EntityId,
        name: String,
    },
    SetParent {
        entity_id: EntityId,
        parent: Option<EntityId>,
    },
    SetTags {
        entity_id: EntityId,
        tags: Vec<String>,
    },
    SetVisibility {
        entity_id: EntityId,
        visible: bool,
    },
    PlaceRelative {
        entity_id: EntityId,
        #[serde(default)]
        target_id: Option<EntityId>,
        relation: SpatialRelation,
        #[serde(default)]
        gap: f32,
    },
    CreateMaterial {
        name: String,
        #[serde(default = "default_color")]
        base_color: [f32; 4],
        #[serde(default)]
        metallic: f32,
        #[serde(default = "default_roughness")]
        roughness: f32,
        #[serde(default)]
        emissive: [f32; 3],
        #[serde(default)]
        emissive_strength: f32,
        #[serde(default = "default_ior")]
        ior: f32,
        #[serde(default)]
        transmission: f32,
        #[serde(default)]
        clearcoat: f32,
    },
    UpdateMaterial {
        material_id: MaterialId,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        base_color: Option<[f32; 4]>,
        #[serde(default)]
        metallic: Option<f32>,
        #[serde(default)]
        roughness: Option<f32>,
        #[serde(default)]
        emissive: Option<[f32; 3]>,
        #[serde(default)]
        emissive_strength: Option<f32>,
        #[serde(default)]
        ior: Option<f32>,
        #[serde(default)]
        transmission: Option<f32>,
        #[serde(default)]
        clearcoat: Option<f32>,
    },
    AssignMaterial {
        entity_id: EntityId,
        material_id: MaterialId,
    },
    CreateLight {
        name: String,
        kind: LightKind,
        #[serde(default)]
        position: [f32; 3],
        #[serde(default = "default_down")]
        direction: [f32; 3],
        #[serde(default = "default_rgb_white")]
        color: [f32; 3],
        #[serde(default = "default_intensity")]
        intensity: f32,
        #[serde(default = "default_range")]
        range: f32,
        #[serde(default = "default_true")]
        cast_shadows: bool,
    },
    UpdateLight {
        light_id: LightId,
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        direction: Option<[f32; 3]>,
        #[serde(default)]
        color: Option<[f32; 3]>,
        #[serde(default)]
        intensity: Option<f32>,
        #[serde(default)]
        range: Option<f32>,
        #[serde(default)]
        cast_shadows: Option<bool>,
        #[serde(default)]
        enabled: Option<bool>,
    },
    DeleteLight {
        light_id: LightId,
    },
    CreateCamera {
        name: String,
        position: [f32; 3],
        target: [f32; 3],
        #[serde(default = "default_fov")]
        fov_y_deg: f32,
        #[serde(default = "default_true")]
        set_active: bool,
    },
    UpdateCamera {
        #[serde(default)]
        camera_id: Option<CameraId>,
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        target: Option<[f32; 3]>,
        #[serde(default)]
        fov_y_deg: Option<f32>,
        #[serde(default)]
        near: Option<f32>,
        #[serde(default)]
        far: Option<f32>,
        #[serde(default)]
        shift_x: Option<f32>,
        #[serde(default)]
        shift_y: Option<f32>,
        #[serde(default)]
        set_active: bool,
    },
    FrameTargets {
        #[serde(default)]
        camera_id: Option<CameraId>,
        #[serde(default)]
        entity_ids: Vec<EntityId>,
        #[serde(default)]
        view_direction: Option<[f32; 3]>,
        #[serde(default = "default_padding")]
        padding: f32,
    },
    UpdateEnvironment {
        #[serde(default)]
        sky_zenith: Option<[f32; 3]>,
        #[serde(default)]
        sky_horizon: Option<[f32; 3]>,
        #[serde(default)]
        ground_color: Option<[f32; 3]>,
        #[serde(default)]
        sun_direction: Option<[f32; 3]>,
        #[serde(default)]
        sun_color: Option<[f32; 3]>,
        #[serde(default)]
        ambient_intensity: Option<f32>,
        #[serde(default)]
        exposure: Option<f32>,
        #[serde(default)]
        show_grid: Option<bool>,
    },
    ClearScene {
        #[serde(default)]
        reset_studio: bool,
    },
    ReplaceMesh {
        entity_id: EntityId,
        mesh: TriMesh,
    },
    // ---------- Phase 2: Half-Edge Modeling, CSG Boolean, Sculpting & Geometry Nodes ----------
    MeshExtrude {
        entity_id: EntityId,
        #[serde(default)]
        face_indices: Vec<usize>,
        /// Optional normal direction filter (e.g. `[0, 1, 0]`) when `face_indices` is empty.
        #[serde(default)]
        normal_filter: Option<[f32; 3]>,
        #[serde(default = "default_min_dot")]
        min_dot: f32,
        distance: f32,
        #[serde(default)]
        direction: Option<[f32; 3]>,
    },
    MeshInset {
        entity_id: EntityId,
        #[serde(default)]
        face_indices: Vec<usize>,
        #[serde(default)]
        normal_filter: Option<[f32; 3]>,
        #[serde(default = "default_min_dot")]
        min_dot: f32,
        thickness: f32,
        #[serde(default)]
        depth: f32,
    },
    MeshBevel {
        entity_id: EntityId,
        width: f32,
        #[serde(default = "default_one_u32")]
        segments: u32,
    },
    MeshSubdivide {
        entity_id: EntityId,
        #[serde(default = "default_one_u32")]
        iterations: u32,
    },
    MeshSmooth {
        entity_id: EntityId,
        #[serde(default = "default_two_u32")]
        iterations: u32,
        #[serde(default = "default_smooth_factor")]
        factor: f32,
    },
    MeshMirror {
        entity_id: EntityId,
        /// 0 = X, 1 = Y, 2 = Z
        axis: u8,
        #[serde(default = "default_true")]
        keep_original: bool,
    },
    MeshBoolean {
        target_entity_id: EntityId,
        cutter_entity_id: EntityId,
        boolean_op: BooleanOp,
        #[serde(default)]
        delete_cutter: bool,
    },
    SculptMesh {
        entity_id: EntityId,
        stroke: SculptStroke,
    },
    SetGeoNodeGraph {
        entity_id: EntityId,
        graph: GeoNodeGraph,
    },
    // ---------- Phase 3: Procedural PBR Shader Node Graph ----------
    SetShaderNodeGraph {
        material_id: MaterialId,
        graph: ShaderNodeGraph,
    },
    // ---------- Phase 4: Keyframe Animation, Skeletal Rigging & Physics Simulation ----------
    AnimAddKeyframe {
        target: TrackTarget,
        time: f32,
        value: [f32; 4],
        #[serde(default)]
        interpolation: InterpolationMode,
    },
    AnimSetTime {
        time: f32,
    },
    AnimConfigure {
        #[serde(default)]
        fps: Option<f32>,
        #[serde(default)]
        duration: Option<f32>,
        #[serde(default)]
        looping: Option<bool>,
    },
    RigAttachChain {
        entity_id: EntityId,
        bones: Vec<(String, [f32; 3])>,
    },
    RigPoseBone {
        entity_id: EntityId,
        bone_index: usize,
        #[serde(default)]
        rotation_deg: Option<[f32; 3]>,
        #[serde(default)]
        translation: Option<[f32; 3]>,
    },
    PhysicsSetRigidBody {
        entity_id: EntityId,
        body: Option<RigidBodyState>,
    },
    PhysicsAttachCloth {
        entity_id: EntityId,
        #[serde(default)]
        pinned_vertices: Vec<u32>,
        #[serde(default = "default_cloth_stiffness")]
        stiffness: f32,
        #[serde(default = "default_cloth_wind")]
        wind: [f32; 3],
    },
    PhysicsStep {
        steps: u32,
        #[serde(default = "default_dt")]
        dt: f32,
    },
    PhysicsBakeToKeyframes {
        frames: u32,
        #[serde(default = "default_fps")]
        fps: f32,
    },
    // ---- Bary Studio v2.0 Cinema Engine Commands ----
    CreateCinemaAsset {
        name: String,
        asset: CinemaAssetSpec,
        #[serde(default)]
        translation: [f32; 3],
        #[serde(default)]
        rotation_deg: [f32; 3],
        #[serde(default = "default_scale")]
        scale: [f32; 3],
        #[serde(default)]
        material_id: Option<MaterialId>,
        #[serde(default)]
        parent: Option<EntityId>,
        #[serde(default)]
        tags: Vec<String>,
    },
    CreateCinemaMaterial {
        name: String,
        #[serde(default)]
        preset: Option<String>,
        #[serde(default)]
        base_color: Option<[f32; 4]>,
        #[serde(default)]
        metallic: Option<f32>,
        #[serde(default)]
        roughness: Option<f32>,
        #[serde(default)]
        emissive: Option<[f32; 3]>,
        #[serde(default)]
        emissive_strength: Option<f32>,
        #[serde(default)]
        ior: Option<f32>,
        #[serde(default)]
        transmission: Option<f32>,
        #[serde(default)]
        clearcoat: Option<f32>,
        #[serde(default)]
        clearcoat_roughness: Option<f32>,
        #[serde(default)]
        subsurface: Option<f32>,
        #[serde(default)]
        subsurface_color: Option<[f32; 3]>,
        #[serde(default)]
        subsurface_radius: Option<[f32; 3]>,
        #[serde(default)]
        anisotropy: Option<f32>,
        #[serde(default)]
        sheen: Option<f32>,
        #[serde(default)]
        sheen_tint: Option<[f32; 3]>,
        #[serde(default)]
        absorption_color: Option<[f32; 3]>,
        #[serde(default)]
        absorption_distance: Option<f32>,
        #[serde(default)]
        dispersion: Option<f32>,
        #[serde(default)]
        procedural_surface: Option<ProceduralSurface>,
    },
    CreateAreaLight {
        name: String,
        #[serde(default)]
        is_disk: bool,
        position: [f32; 3],
        target: [f32; 3],
        #[serde(default = "default_area_wh")]
        size: [f32; 2],
        #[serde(default = "default_rgb_white")]
        color: [f32; 3],
        #[serde(default = "default_area_intensity")]
        intensity: f32,
        #[serde(default = "default_spread")]
        spread_deg: f32,
        #[serde(default = "default_true")]
        visible_to_camera: bool,
    },
    SetCinemaEnvironment {
        #[serde(default)]
        sky_model: Option<SkyModel>,
        #[serde(default)]
        sun_elevation_deg: Option<f32>,
        #[serde(default)]
        sun_azimuth_deg: Option<f32>,
        #[serde(default)]
        turbidity: Option<f32>,
        #[serde(default)]
        ozone: Option<f32>,
        #[serde(default)]
        hdri_path: Option<String>,
        #[serde(default)]
        fog_density: Option<f32>,
        #[serde(default)]
        fog_height_falloff: Option<f32>,
        #[serde(default)]
        fog_anisotropy: Option<f32>,
        #[serde(default)]
        fog_albedo: Option<[f32; 3]>,
        #[serde(default)]
        tone_mapper: Option<ToneMapper>,
        #[serde(default)]
        exposure: Option<f32>,
        #[serde(default)]
        ambient_intensity: Option<f32>,
        #[serde(default)]
        bloom_intensity: Option<f32>,
        #[serde(default)]
        bloom_threshold: Option<f32>,
        #[serde(default)]
        vignette: Option<f32>,
        #[serde(default)]
        chromatic_aberration: Option<f32>,
        #[serde(default)]
        film_grain: Option<f32>,
        #[serde(default)]
        bokeh_blades: Option<u32>,
        #[serde(default)]
        shutter_angle: Option<f32>,
    },
    ApplyLightingRig {
        preset: String,
        #[serde(default)]
        target: [f32; 3],
        #[serde(default = "default_rig_scale")]
        scale: f32,
    },
}

fn default_area_wh() -> [f32; 2] {
    [2.0, 2.0]
}
fn default_area_intensity() -> f32 {
    8.0
}
fn default_spread() -> f32 {
    150.0
}
fn default_rig_scale() -> f32 {
    1.0
}

fn default_cloth_stiffness() -> f32 {
    0.92
}
fn default_cloth_wind() -> [f32; 3] {
    [0.6, 0.0, 0.2]
}
fn default_dt() -> f32 {
    1.0 / 60.0
}
fn default_fps() -> f32 {
    30.0
}

fn default_min_dot() -> f32 {
    0.85
}
fn default_one_u32() -> u32 {
    1
}
fn default_two_u32() -> u32 {
    2
}
fn default_smooth_factor() -> f32 {
    0.4
}

fn default_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn default_true() -> bool {
    true
}
fn default_color() -> [f32; 4] {
    [0.8, 0.8, 0.8, 1.0]
}
fn default_roughness() -> f32 {
    0.45
}
fn default_ior() -> f32 {
    1.5
}
fn default_down() -> [f32; 3] {
    [-0.5, -0.8, -0.3]
}
fn default_rgb_white() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn default_intensity() -> f32 {
    3.0
}
fn default_range() -> f32 {
    25.0
}
fn default_fov() -> f32 {
    45.0
}
fn default_padding() -> f32 {
    1.35
}

/// Structured output returned from executing a command (carries newly created IDs for AI chaining).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CommandResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<EntityId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material_id: Option<MaterialId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light_id: Option<LightId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_id: Option<CameraId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_id: Option<MeshId>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchResult {
    pub dry_run: bool,
    pub label: String,
    pub steps_executed: usize,
    pub results: Vec<CommandResult>,
    pub scene_version: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandLogEntry {
    pub seq: u64,
    pub source: CommandSource,
    pub label: String,
    pub steps: usize,
    pub scene_version: u64,
}

struct HistoryEntry {
    label: String,
    before: CompactSceneSnapshot,
    after: CompactSceneSnapshot,
}

/// Default maximum undo/redo history entries to bound memory during long AI sessions.
pub const DEFAULT_MAX_HISTORY_DEPTH: usize = 200;

/// Owns the authoritative `Scene`, transactional Undo/Redo history, named checkpoints, and audit log.
pub struct CommandEngine {
    scene: Scene,
    undo_stack: VecDeque<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    snapshots: BTreeMap<String, CompactSceneSnapshot>,
    pool: AssetPool,
    log: VecDeque<CommandLogEntry>,
    max_history_depth: usize,
    next_log_seq: u64,
}

impl CommandEngine {
    pub fn new(scene: Scene) -> Self {
        Self::with_max_history_depth(scene, DEFAULT_MAX_HISTORY_DEPTH)
    }

    pub fn with_max_history_depth(scene: Scene, max_history_depth: usize) -> Self {
        Self {
            scene,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            snapshots: BTreeMap::new(),
            pool: AssetPool::default(),
            log: VecDeque::new(),
            max_history_depth,
            next_log_seq: 1,
        }
    }

    pub fn studio_default() -> Self {
        Self::new(Scene::new_studio_default())
    }

    #[inline]
    pub fn max_history_depth(&self) -> usize {
        self.max_history_depth
    }

    /// Update the maximum Undo/Redo stack depth, immediately evicting oldest history if reduced.
    pub fn set_max_history_depth(&mut self, max_depth: usize) {
        self.max_history_depth = max_depth;
        let mut evicted = false;
        while self.undo_stack.len() > self.max_history_depth {
            self.undo_stack.pop_front();
            evicted = true;
        }
        if self.redo_stack.len() > self.max_history_depth {
            let excess = self.redo_stack.len() - self.max_history_depth;
            self.redo_stack.drain(0..excess);
            evicted = true;
        }
        if evicted {
            self.pool.sweep_dead();
        }
    }

    #[inline]
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Direct mutable access for transient non-command runtime ops (e.g. viewport orbit or BVH caching).
    #[inline]
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn recent_log(&self) -> &VecDeque<CommandLogEntry> {
        &self.log
    }

    pub fn snapshot_names(&self) -> Vec<String> {
        self.snapshots.keys().cloned().collect()
    }

    /// Inspect deduplication statistics across the Undo stack, Redo stack, and named checkpoints.
    pub fn history_pool_stats(&self) -> HistoryPoolStats {
        let all_snaps = self
            .undo_stack
            .iter()
            .flat_map(|e| [&e.before, &e.after])
            .chain(self.redo_stack.iter().flat_map(|e| [&e.before, &e.after]))
            .chain(self.snapshots.values());
        compute_pool_stats(
            self.undo_stack.len(),
            self.redo_stack.len(),
            self.snapshots.len(),
            all_snaps,
        )
    }

    /// Replace the scene wholesale while pushing an undo record (e.g. after asset import or physics bake).
    pub fn commit_external_mutation(
        &mut self,
        label: impl Into<String>,
        source: CommandSource,
        mutator: impl FnOnce(&mut Scene) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let label = label.into();
        let before = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        if let Err(err) = mutator(&mut self.scene) {
            self.scene = before.restore();
            return Err(err);
        }
        self.scene.bump_version();
        let after = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        self.push_history(label.clone(), before, after);
        self.push_log(source, label, 1);
        Ok(())
    }

    pub fn execute(
        &mut self,
        command: Command,
        source: CommandSource,
    ) -> Result<CommandResult, CommandError> {
        let label = command_label(&command);
        let batch = self.execute_batch(vec![command], label, source, false)?;
        Ok(batch.results.into_iter().next().unwrap_or_default())
    }

    /// Execute an ordered list of commands as a single atomic transaction.
    /// If any step fails, zero mutations leak to `self.scene`.
    /// When `dry_run == true`, validates every command and returns projected results without committing.
    pub fn execute_batch(
        &mut self,
        commands: Vec<Command>,
        label: impl Into<String>,
        source: CommandSource,
        dry_run: bool,
    ) -> Result<BatchResult, CommandError> {
        let label = label.into();
        let before = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        let mut results = Vec::with_capacity(commands.len());

        for (step, cmd) in commands.into_iter().enumerate() {
            match apply_command(&mut self.scene, cmd) {
                Ok(res) => results.push(res),
                Err(err) => {
                    self.scene = before.restore();
                    return Err(CommandError::BatchFailed {
                        step,
                        message: err.to_string(),
                    });
                }
            }
        }

        let steps_executed = results.len();
        let scene_version = if dry_run {
            let projected_ver = self.scene.version.wrapping_add(1).max(1);
            self.scene = before.restore();
            projected_ver
        } else {
            self.scene.bump_version();
            let ver = self.scene.version;
            let after = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
            self.push_history(label.clone(), before, after);
            self.push_log(source, label.clone(), steps_executed);
            ver
        };

        Ok(BatchResult {
            dry_run,
            label,
            steps_executed,
            results,
            scene_version,
        })
    }

    /// Execute an ordered list of raw JSON command objects as a single atomic transaction
    /// with native intra-batch symbolic `"as"` / `"$alias"` ID binding and substitution.
    ///
    /// - Any item may include `"as": "alias_name"` to bind IDs created by that step
    ///   (`entity_id`, `material_id`, `light_id`, `camera_id`, `mesh_id`).
    /// - Subsequent items may reference `"$alias_name"` (context-aware or primary ID)
    ///   or `"$alias_name.entity_id"` / `"$alias_name.material_id"` / `"$alias_name.mesh_id"` /
    ///   `"$alias_name.light_id"` / `"$alias_name.camera_id"` inside any JSON field.
    /// - Supports full atomic rollback on error (including unresolved `$alias` names with exact
    ///   step index) and non-mutating `dry_run` validation.
    #[cfg(feature = "full")]
    pub fn execute_batch_json(
        &mut self,
        items: &[serde_json::Value],
        source: CommandSource,
        dry_run: bool,
    ) -> Result<BatchJsonOutcome, CommandError> {
        self.execute_batch_json_with_label(items, "JSON Batch", source, dry_run)
    }

    /// Execute a labeled JSON command batch with native intra-batch `"as"` / `"$alias"` bindings.
    #[cfg(feature = "full")]
    pub fn execute_batch_json_with_label(
        &mut self,
        items: &[serde_json::Value],
        label: impl Into<String>,
        source: CommandSource,
        dry_run: bool,
    ) -> Result<BatchJsonOutcome, CommandError> {
        let label = label.into();
        let before = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        let mut results = Vec::with_capacity(items.len());
        let mut bindings: BTreeMap<String, AliasBinding> = BTreeMap::new();
        let mut aliases_out: BTreeMap<String, serde_json::Value> = BTreeMap::new();

        for (step, raw_item) in items.iter().enumerate() {
            let (alias_name, cmd) = match parse_and_resolve_batch_item(raw_item, &bindings) {
                Ok(parsed) => parsed,
                Err(message) => {
                    self.scene = before.restore();
                    return Err(CommandError::BatchFailed { step, message });
                }
            };

            let res = match apply_command(&mut self.scene, cmd) {
                Ok(r) => r,
                Err(err) => {
                    self.scene = before.restore();
                    return Err(CommandError::BatchFailed {
                        step,
                        message: err.to_string(),
                    });
                }
            };

            if let Some(alias) = alias_name {
                let binding = AliasBinding::from_result(&res);
                if binding.primary_id().is_none() {
                    self.scene = before.restore();
                    return Err(CommandError::BatchFailed {
                        step,
                        message: format!(
                            "command with alias '{alias}' produced no bindable ID (entity/material/light/camera/mesh)"
                        ),
                    });
                }
                aliases_out.insert(alias.clone(), binding.to_json_value());
                bindings.insert(alias, binding);
            }

            results.push(res);
        }

        let steps_executed = results.len();
        let scene_version = if dry_run {
            let projected_ver = self.scene.version.wrapping_add(1).max(1);
            self.scene = before.restore();
            projected_ver
        } else {
            self.scene.bump_version();
            let ver = self.scene.version;
            let after = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
            self.push_history(label.clone(), before, after);
            self.push_log(source, label.clone(), steps_executed);
            ver
        };

        Ok(BatchJsonOutcome {
            dry_run,
            label,
            steps_executed,
            results,
            aliases: aliases_out,
            scene_version,
        })
    }

    pub fn undo(&mut self, source: CommandSource) -> Result<String, CommandError> {
        let entry = self
            .undo_stack
            .pop_back()
            .ok_or(CommandError::NothingToUndo)?;
        let label = entry.label.clone();
        let prev_ver = self.scene.version;
        self.scene = entry.before.restore();
        self.scene.version = prev_ver.max(self.scene.version).wrapping_add(1);
        self.redo_stack.push(entry);
        self.push_log(source, format!("Undo: {label}"), 1);
        Ok(label)
    }

    pub fn redo(&mut self, source: CommandSource) -> Result<String, CommandError> {
        let entry = self.redo_stack.pop().ok_or(CommandError::NothingToRedo)?;
        let label = entry.label.clone();
        let prev_ver = self.scene.version;
        self.scene = entry.after.restore();
        self.scene.version = prev_ver.max(self.scene.version).wrapping_add(1);
        if self.max_history_depth > 0 {
            let mut evicted = false;
            while self.undo_stack.len() >= self.max_history_depth {
                self.undo_stack.pop_front();
                evicted = true;
            }
            self.undo_stack.push_back(entry);
            if evicted {
                self.pool.sweep_dead();
            }
        } else {
            self.pool.sweep_dead();
        }
        self.push_log(source, format!("Redo: {label}"), 1);
        Ok(label)
    }

    pub fn create_snapshot(&mut self, name: impl Into<String>) -> String {
        let name = name.into();
        let snap = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        self.snapshots.insert(name.clone(), snap);
        name
    }

    pub fn restore_snapshot(
        &mut self,
        name: &str,
        source: CommandSource,
    ) -> Result<(), CommandError> {
        let target = self
            .snapshots
            .get(name)
            .cloned()
            .ok_or_else(|| CommandError::SnapshotNotFound(name.to_string()))?;
        let before = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        let prev_ver = self.scene.version;
        self.scene = target.restore();
        self.scene.version = prev_ver.max(self.scene.version).wrapping_add(1);
        let after = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        self.push_history(format!("Restore snapshot '{name}'"), before, after);
        self.push_log(source, format!("Restore snapshot '{name}'"), 1);
        Ok(())
    }

    /// Save scene to a compact, shared-mesh deduplicated gzip-compressed `.barys` project file.
    /// Fully compatible with legacy plain-JSON and gzip v2 `.barys` loaders.
    pub fn save_project(&self, path: impl AsRef<Path>) -> Result<(), CommandError> {
        self.save_project_path(path.as_ref())
    }

    fn save_project_path(&self, path: &Path) -> Result<(), CommandError> {
        let compressed = serialize_compact_barys(&self.scene)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, compressed)?;
        Ok(())
    }

    /// Load a `.barys` project file, transparently handling both gzip-compressed v2 `.barys`
    /// and legacy uncompressed plain-JSON `.barys` files!
    pub fn load_project(
        &mut self,
        path: impl AsRef<Path>,
        source: CommandSource,
    ) -> Result<(), CommandError> {
        self.load_project_path(path.as_ref(), source)
    }

    fn load_project_path(&mut self, path: &Path, source: CommandSource) -> Result<(), CommandError> {
        let raw = std::fs::read(path)?;
        let loaded = deserialize_barys(&raw)?;
        let before = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        let prev_ver = self.scene.version;
        self.scene = loaded;
        self.scene.version = prev_ver.max(self.scene.version).wrapping_add(1);
        let after = CompactSceneSnapshot::capture(&self.scene, &mut self.pool);
        let label = format!("Load project {}", path.display());
        self.push_history(label.clone(), before, after);
        self.push_log(source, label, 1);
        Ok(())
    }

    fn push_history(
        &mut self,
        label: String,
        before: CompactSceneSnapshot,
        after: CompactSceneSnapshot,
    ) {
        if self.max_history_depth == 0 {
            self.undo_stack.clear();
            self.redo_stack.clear();
            self.pool.sweep_dead();
            return;
        }
        let mut evicted = !self.redo_stack.is_empty();
        while self.undo_stack.len() >= self.max_history_depth {
            self.undo_stack.pop_front();
            evicted = true;
        }
        self.undo_stack.push_back(HistoryEntry {
            label,
            before,
            after,
        });
        self.redo_stack.clear();
        if evicted {
            self.pool.sweep_dead();
        }
    }

    fn push_log(&mut self, source: CommandSource, label: String, steps: usize) {
        if self.log.len() >= 200 {
            self.log.pop_front();
        }
        let seq = self.next_log_seq;
        self.next_log_seq += 1;
        self.log.push_back(CommandLogEntry {
            seq,
            source,
            label,
            steps,
            scene_version: self.scene.version,
        });
    }
}

fn lbl_str(tag: &str, name: &str) -> String {
    let mut s = String::with_capacity(tag.len() + name.len() + 1);
    s.push_str(tag);
    s.push(' ');
    s.push_str(name);
    s
}

fn lbl_id(tag: &str, id: u64) -> String {
    format!("{tag} #{id}")
}

#[inline(never)]
fn command_label(cmd: &Command) -> String {
    match cmd {
        Command::CreatePrimitive { name, .. } => lbl_str("Create", name),
        Command::TransformEntity { entity_id, .. } => lbl_id("Transform", entity_id.0),
        #[cfg(feature = "full")]
        Command::DuplicateEntity { entity_id, .. } => lbl_id("Duplicate", entity_id.0),
        #[cfg(feature = "full")]
        Command::DeleteEntity { entity_id, .. } => lbl_id("Delete", entity_id.0),
        #[cfg(feature = "full")]
        Command::RenameEntity { entity_id, .. } => lbl_id("Rename", entity_id.0),
        Command::SetParent { entity_id, .. } => lbl_id("Reparent", entity_id.0),
        Command::SetTags { entity_id, .. } => lbl_id("SetTags", entity_id.0),
        #[cfg(feature = "full")]
        Command::SetVisibility { entity_id, .. } => lbl_id("Visibility", entity_id.0),
        #[cfg(feature = "full")]
        Command::PlaceRelative { entity_id, .. } => lbl_id("PlaceRelative", entity_id.0),
        #[cfg(feature = "full")]
        Command::CreateMaterial { name, .. } => lbl_str("CreateMaterial", name),
        #[cfg(feature = "full")]
        Command::UpdateMaterial { material_id, .. } => lbl_id("UpdateMaterial", material_id.0),
        Command::AssignMaterial { entity_id, .. } => lbl_id("AssignMaterial", entity_id.0),
        #[cfg(feature = "full")]
        Command::CreateLight { name, .. } => lbl_str("CreateLight", name),
        #[cfg(feature = "full")]
        Command::UpdateLight { light_id, .. } => lbl_id("UpdateLight", light_id.0),
        #[cfg(feature = "full")]
        Command::DeleteLight { light_id } => lbl_id("DeleteLight", light_id.0),
        #[cfg(feature = "full")]
        Command::CreateCamera { name, .. } => lbl_str("CreateCamera", name),
        Command::UpdateCamera { .. } => "UpdateCamera".into(),
        Command::FrameTargets { .. } => "FrameTargets".into(),
        #[cfg(feature = "full")]
        Command::UpdateEnvironment { .. } => "UpdateEnvironment".into(),
        Command::ClearScene { reset_studio } => {
            if *reset_studio { "Reset Studio Scene".into() } else { "Clear Scene".into() }
        }
        #[cfg(feature = "full")]
        Command::ReplaceMesh { entity_id, .. } => lbl_id("EditMesh", entity_id.0),
        Command::MeshExtrude { entity_id, .. } => lbl_id("Extrude", entity_id.0),
        Command::MeshInset { entity_id, .. } => lbl_id("Inset", entity_id.0),
        Command::MeshBevel { entity_id, .. } => lbl_id("Bevel", entity_id.0),
        Command::MeshSubdivide { entity_id, .. } => lbl_id("Subdivide", entity_id.0),
        Command::MeshSmooth { entity_id, .. } => lbl_id("Smooth", entity_id.0),
        Command::MeshMirror { entity_id, .. } => lbl_id("Mirror", entity_id.0),
        Command::MeshBoolean { target_entity_id, .. } => lbl_id("Boolean", target_entity_id.0),
        #[cfg(feature = "full")]
        Command::SculptMesh { entity_id, .. } => lbl_id("Sculpt", entity_id.0),
        #[cfg(feature = "full")]
        Command::SetGeoNodeGraph { entity_id, .. } => lbl_id("GeoNodes", entity_id.0),
        #[cfg(feature = "full")]
        Command::SetShaderNodeGraph { material_id, .. } => lbl_id("ShaderNodes", material_id.0),
        #[cfg(feature = "full")]
        Command::AnimAddKeyframe { .. } => "AddKeyframe".into(),
        #[cfg(feature = "full")]
        Command::AnimSetTime { .. } => "ScrubAnim".into(),
        Command::AnimConfigure { .. } => "ConfigureAnimation".into(),
        #[cfg(feature = "full")]
        Command::RigAttachChain { entity_id, .. } => lbl_id("AttachRig", entity_id.0),
        #[cfg(feature = "full")]
        Command::RigPoseBone { entity_id, .. } => lbl_id("PoseBone", entity_id.0),
        #[cfg(feature = "full")]
        Command::PhysicsSetRigidBody { entity_id, .. } => lbl_id("RigidBody", entity_id.0),
        #[cfg(feature = "full")]
        Command::PhysicsAttachCloth { entity_id, .. } => lbl_id("AttachCloth", entity_id.0),
        #[cfg(feature = "full")]
        Command::PhysicsStep { .. } => "PhysicsStep".into(),
        #[cfg(feature = "full")]
        Command::PhysicsBakeToKeyframes { .. } => "BakePhysics".into(),
        Command::CreateCinemaAsset { name, .. } => lbl_str("CinemaAsset", name),
        Command::CreateCinemaMaterial { name, .. } => lbl_str("CinemaMaterial", name),
        Command::CreateAreaLight { name, .. } => lbl_str("AreaLight", name),
        Command::SetCinemaEnvironment { .. } => "SetCinemaEnvironment".into(),
        #[cfg(feature = "full")]
        Command::ApplyLightingRig { preset, .. } => lbl_str("LightingRig", preset),
        #[cfg(not(feature = "full"))]
        _ => "Command".into(),
    }
}

fn validate_vec3_finite(label: &str, v: [f32; 3]) -> Result<Vec3, SceneError> {
    let vec = Vec3::from_array(v);
    if !vec.is_finite() {
        return Err(SceneError::InvalidTransform(format!(
            "non-finite {label}: {v:?}"
        )));
    }
    Ok(vec)
}

fn apply_command(scene: &mut Scene, cmd: Command) -> Result<CommandResult, SceneError> {
    match cmd {
        Command::CreatePrimitive {
            name,
            primitive,
            translation,
            rotation_deg,
            scale,
            material_id,
            parent,
            tags,
            metadata,
        } => {
            if let Some(mid) = material_id
                && !scene.materials.contains_key(&mid) {
                    return Err(SceneError::MaterialNotFound(mid));
                }
            if let Some(pid) = parent
                && !scene.entities.contains_key(&pid) {
                    return Err(SceneError::EntityNotFound(pid));
                }
            let t_vec = validate_vec3_finite("translation", translation)?;
            let r_vec = validate_vec3_finite("rotation_deg", rotation_deg)?;
            let s_vec = validate_vec3_finite("scale", scale)?;
            let transform = Transform::from_euler_deg(t_vec, r_vec, s_vec);
            transform.validate().map_err(SceneError::InvalidTransform)?;
            let id = scene.create_primitive_entity(
                name.clone(),
                primitive,
                transform,
                material_id,
                tags,
            );
            let created_mesh_id = if let Some(ent) = scene.entities.get_mut(&id) {
                ent.parent = parent;
                ent.metadata = metadata;
                ent.mesh_id
            } else {
                None
            };
            Ok(CommandResult {
                entity_id: Some(id),
                mesh_id: created_mesh_id,
                summary: format!("Created entity '{name}' (id={id})"),
                ..Default::default()
            })
        }
        Command::TransformEntity {
            entity_id,
            translation,
            rotation_deg,
            scale,
            relative,
        } => {
            let t_opt = translation
                .map(|v| validate_vec3_finite("translation", v))
                .transpose()?;
            let r_opt = rotation_deg
                .map(|v| validate_vec3_finite("rotation_deg", v))
                .transpose()?;
            let s_opt = scale
                .map(|v| validate_vec3_finite("scale", v))
                .transpose()?;

            let current = scene
                .entities
                .get(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?
                .transform;
            let mut next = current;
            if relative {
                if let Some(t) = t_opt {
                    next.translation += t;
                }
                if let Some(r) = r_opt {
                    let cur = next.euler_deg();
                    next.set_euler_deg(cur + r);
                }
                if let Some(s) = s_opt {
                    next.scale *= s;
                }
            } else {
                if let Some(t) = t_opt {
                    next.translation = t;
                }
                if let Some(r) = r_opt {
                    next.set_euler_deg(r);
                }
                if let Some(s) = s_opt {
                    next.scale = s;
                }
            }
            scene.set_entity_transform(entity_id, next)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Transformed entity #{entity_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::DuplicateEntity {
            entity_id,
            new_name,
            offset,
        } => {
            let off_vec = validate_vec3_finite("offset", offset)?;
            let src = scene
                .entities
                .get(&entity_id)
                .cloned()
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            // Share `src.mesh_id` by default (zero mesh deep-copy!); destructive mesh edits
            // automatically perform Copy-on-Write if a MeshId is referenced by > 1 entity.
            let shared_mesh_id = if let Some(mid) = src.mesh_id {
                if !scene.meshes.contains_key(&mid) {
                    return Err(SceneError::MeshNotFound(mid));
                }
                Some(mid)
            } else {
                None
            };
            let id = scene.alloc_entity_id();
            let name = new_name.unwrap_or_else(|| format!("{}_Copy", src.name));
            let mut transform = src.transform;
            transform.translation += off_vec;
            transform.validate().map_err(SceneError::InvalidTransform)?;
            scene.entities.insert(
                id,
                Entity {
                    id,
                    name: name.clone(),
                    parent: src.parent,
                    transform,
                    mesh_id: shared_mesh_id,
                    material_id: src.material_id,
                    primitive: src.primitive,
                    geo_node_graph: src.geo_node_graph,
                    rig: src.rig,
                    rigid_body: src.rigid_body,
                    cloth: src.cloth,
                    visible: src.visible,
                    locked: src.locked,
                    tags: src.tags,
                    metadata: src.metadata,
                },
            );
            Ok(CommandResult {
                entity_id: Some(id),
                mesh_id: shared_mesh_id,
                summary: format!("Duplicated #{entity_id} as '{name}' (id={id})"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::DeleteEntity {
            entity_id,
            recursive,
        } => {
            if !scene.entities.contains_key(&entity_id) {
                return Err(SceneError::EntityNotFound(entity_id));
            }
            let mut to_remove = vec![entity_id];
            if recursive {
                let mut i = 0;
                while i < to_remove.len() {
                    let cur = to_remove[i];
                    i += 1;
                    let children: Vec<EntityId> = scene
                        .entities
                        .values()
                        .filter(|e| e.parent == Some(cur))
                        .map(|e| e.id)
                        .collect();
                    to_remove.extend(children);
                }
            } else {
                let parent = scene.entities.get(&entity_id).and_then(|e| e.parent);
                for ent in scene.entities.values_mut() {
                    if ent.parent == Some(entity_id) {
                        ent.parent = parent;
                    }
                }
            }
            let removed_count = to_remove.len();
            for id in to_remove {
                scene.entities.remove(&id);
            }
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Deleted {removed_count} entity(s) starting at #{entity_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::RenameEntity { entity_id, name } => {
            let ent = scene
                .entities
                .get_mut(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            ent.name = name.clone();
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Renamed #{entity_id} to '{name}'"),
                ..Default::default()
            })
        }
        Command::SetParent { entity_id, parent } => {
            scene.set_parent(entity_id, parent)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Updated parent of #{entity_id} to {parent:?}"),
                ..Default::default()
            })
        }
        Command::SetTags { entity_id, tags } => {
            let ent = scene
                .entities
                .get_mut(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            ent.tags = tags;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Updated tags on #{entity_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::SetVisibility { entity_id, visible } => {
            let ent = scene
                .entities
                .get_mut(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            ent.visible = visible;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Set #{entity_id} visible={visible}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::PlaceRelative {
            entity_id,
            target_id,
            relation,
            gap,
        } => {
            if !gap.is_finite() {
                return Err(SceneError::InvalidTransform(format!("non-finite gap: {gap}")));
            }
            let world_delta =
                scene.compute_relative_placement_delta(entity_id, target_id, relation, gap)?;
            let parent_inv = scene
                .entities
                .get(&entity_id)
                .and_then(|e| e.parent)
                .map(|pid| scene.world_matrix(pid).inverse())
                .unwrap_or(bary_math::Mat4::IDENTITY);
            let local_delta = parent_inv.transform_vector3(world_delta);
            let ent = scene
                .entities
                .get_mut(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            ent.transform.translation += local_delta;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!(
                    "Placed #{entity_id} ({relation:?}, gap={gap}) delta=[{:.3}, {:.3}, {:.3}]",
                    world_delta.x, world_delta.y, world_delta.z
                ),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::CreateMaterial {
            name,
            base_color,
            metallic,
            roughness,
            emissive,
            emissive_strength,
            ior,
            transmission,
            clearcoat,
        } => {
            let mat = PbrMaterial {
                id: MaterialId(0),
                name: name.clone(),
                base_color,
                metallic: metallic.clamp(0.0, 1.0),
                roughness: roughness.clamp(0.02, 1.0),
                emissive,
                emissive_strength: emissive_strength.max(0.0),
                ior: ior.clamp(1.0, 3.0),
                transmission: transmission.clamp(0.0, 1.0),
                clearcoat: clearcoat.clamp(0.0, 1.0),
                clearcoat_roughness: 0.1,
                double_sided: false,
                albedo_texture: None,
                normal_texture: None,
                metallic_roughness_texture: None,
                emissive_texture: None,
                shader_graph: None,
                ..PbrMaterial::default_clay(MaterialId(0), "")
            };
            let id = scene.add_material(mat);
            Ok(CommandResult {
                material_id: Some(id),
                summary: format!("Created material '{name}' (id={id})"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::UpdateMaterial {
            material_id,
            name,
            base_color,
            metallic,
            roughness,
            emissive,
            emissive_strength,
            ior,
            transmission,
            clearcoat,
        } => {
            let mat = scene
                .materials
                .get_mut(&material_id)
                .ok_or(SceneError::MaterialNotFound(material_id))?;
            if let Some(n) = name {
                mat.name = n;
            }
            if let Some(c) = base_color {
                mat.base_color = c;
            }
            if let Some(m) = metallic {
                mat.metallic = m.clamp(0.0, 1.0);
            }
            if let Some(r) = roughness {
                mat.roughness = r.clamp(0.02, 1.0);
            }
            if let Some(e) = emissive {
                mat.emissive = e;
            }
            if let Some(es) = emissive_strength {
                mat.emissive_strength = es.max(0.0);
            }
            if let Some(i) = ior {
                mat.ior = i.clamp(1.0, 3.0);
            }
            if let Some(t) = transmission {
                mat.transmission = t.clamp(0.0, 1.0);
            }
            if let Some(cc) = clearcoat {
                mat.clearcoat = cc.clamp(0.0, 1.0);
            }
            Ok(CommandResult {
                material_id: Some(material_id),
                summary: format!("Updated material #{material_id}"),
                ..Default::default()
            })
        }
        Command::AssignMaterial {
            entity_id,
            material_id,
        } => {
            if !scene.materials.contains_key(&material_id) {
                return Err(SceneError::MaterialNotFound(material_id));
            }
            let ent = scene
                .entities
                .get_mut(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            ent.material_id = Some(material_id);
            Ok(CommandResult {
                entity_id: Some(entity_id),
                material_id: Some(material_id),
                summary: format!("Assigned material #{material_id} to entity #{entity_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::CreateLight {
            name,
            kind,
            position,
            direction,
            color,
            intensity,
            range,
            cast_shadows,
        } => {
            let id = scene.alloc_light_id();
            scene.lights.insert(
                id,
                Light {
                    id,
                    name: name.clone(),
                    kind,
                    position: Vec3::from_array(position),
                    direction: Vec3::from_array(direction).normalize_or(Vec3::NEG_Y),
                    color,
                    intensity: intensity.max(0.0),
                    unit: bary_scene::LightUnit::Legacy,
                    range: range.max(0.1),
                    inner_cone_deg: 25.0,
                    outer_cone_deg: 42.0,
                    cast_shadows,
                    enabled: true,
                    size: [1.0, 1.0],
                    up: Vec3::Y,
                    spread_deg: 180.0,
                    visible_to_camera: matches!(kind, LightKind::RectArea | LightKind::DiskArea),
                },
            );
            Ok(CommandResult {
                light_id: Some(id),
                summary: format!("Created light '{name}' (id={id})"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::UpdateLight {
            light_id,
            position,
            direction,
            color,
            intensity,
            range,
            cast_shadows,
            enabled,
        } => {
            let light = scene
                .lights
                .get_mut(&light_id)
                .ok_or(SceneError::LightNotFound(light_id))?;
            if let Some(p) = position {
                light.position = Vec3::from_array(p);
            }
            if let Some(d) = direction {
                light.direction = Vec3::from_array(d).normalize_or(Vec3::NEG_Y);
            }
            if let Some(c) = color {
                light.color = c;
            }
            if let Some(i) = intensity {
                light.intensity = i.max(0.0);
            }
            if let Some(r) = range {
                light.range = r.max(0.1);
            }
            if let Some(cs) = cast_shadows {
                light.cast_shadows = cs;
            }
            if let Some(en) = enabled {
                light.enabled = en;
            }
            Ok(CommandResult {
                light_id: Some(light_id),
                summary: format!("Updated light #{light_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::DeleteLight { light_id } => {
            scene
                .lights
                .remove(&light_id)
                .ok_or(SceneError::LightNotFound(light_id))?;
            Ok(CommandResult {
                light_id: Some(light_id),
                summary: format!("Deleted light #{light_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::CreateCamera {
            name,
            position,
            target,
            fov_y_deg,
            set_active,
        } => {
            let id = scene.alloc_camera_id();
            scene.cameras.insert(
                id,
                Camera {
                    id,
                    name: name.clone(),
                    position: Vec3::from_array(position),
                    target: Vec3::from_array(target),
                    up: Vec3::Y,
                    fov_y_deg: fov_y_deg.clamp(5.0, 140.0),
                    near: 0.005,
                    far: 500.0,
                    shift_x: 0.0,
                    shift_y: 0.0,
                    ortho_half_height: 0.0,
                    dof_focus_distance: 0.0,
                    dof_aperture: 0.0,
                },
            );
            if set_active {
                scene.active_camera = id;
            }
            Ok(CommandResult {
                camera_id: Some(id),
                summary: format!("Created camera '{name}' (id={id})"),
                ..Default::default()
            })
        }
        Command::UpdateCamera {
            camera_id,
            position,
            target,
            fov_y_deg,
            near,
            far,
            shift_x,
            shift_y,
            set_active,
        } => {
            let cid = camera_id.unwrap_or(scene.active_camera);
            let cam = scene
                .cameras
                .get_mut(&cid)
                .ok_or(SceneError::CameraNotFound(cid))?;
            if let Some(p) = position {
                cam.position = Vec3::from_array(p);
            }
            if let Some(t) = target {
                cam.target = Vec3::from_array(t);
            }
            if let Some(fov) = fov_y_deg {
                cam.fov_y_deg = fov.clamp(5.0, 140.0);
            }
            if let Some(n) = near {
                cam.near = n.clamp(1e-4, 1e4);
                if cam.far <= cam.near + 0.1 {
                    cam.far = cam.near + 100.0;
                }
            }
            if let Some(f) = far {
                cam.far = f.max(cam.near + 0.1);
            }
            if let Some(sx) = shift_x {
                cam.shift_x = sx.clamp(-2.0, 2.0);
            }
            if let Some(sy) = shift_y {
                cam.shift_y = sy.clamp(-2.0, 2.0);
            }
            if set_active {
                scene.active_camera = cid;
            }
            Ok(CommandResult {
                camera_id: Some(cid),
                summary: format!("Updated camera #{cid}"),
                ..Default::default()
            })
        }
        Command::FrameTargets {
            camera_id,
            entity_ids,
            view_direction,
            padding,
        } => {
            let cid = camera_id.unwrap_or(scene.active_camera);
            if !scene.cameras.contains_key(&cid) {
                return Err(SceneError::CameraNotFound(cid));
            }
            let aabb = if entity_ids.is_empty() {
                scene.scene_bounds(false)
            } else {
                let mut total = Aabb::EMPTY;
                for id in entity_ids {
                    let b = scene.world_aabb(id).ok_or(SceneError::EntityNotFound(id))?;
                    total.expand_aabb(b);
                }
                total
            };
            let cam = scene.cameras.get_mut(&cid).unwrap();
            let dir = view_direction
                .map(Vec3::from_array)
                .unwrap_or_else(|| (cam.position - cam.target).normalize_or(Vec3::new(0.6, 0.45, 0.7)));
            cam.frame_aabb(aabb, dir, padding);
            Ok(CommandResult {
                camera_id: Some(cid),
                summary: format!("Framed camera #{cid} onto targets"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::UpdateEnvironment {
            sky_zenith,
            sky_horizon,
            ground_color,
            sun_direction,
            sun_color,
            ambient_intensity,
            exposure,
            show_grid,
        } => {
            if let Some(v) = sky_zenith {
                scene.environment.sky_zenith = v;
            }
            if let Some(v) = sky_horizon {
                scene.environment.sky_horizon = v;
            }
            if let Some(v) = ground_color {
                scene.environment.ground_color = v;
            }
            if let Some(v) = sun_direction {
                scene.environment.sun_direction = Vec3::from_array(v).normalize_or(Vec3::NEG_Y);
            }
            if let Some(v) = sun_color {
                scene.environment.sun_color = v;
            }
            if let Some(v) = ambient_intensity {
                scene.environment.ambient_intensity = v.max(0.0);
            }
            if let Some(v) = exposure {
                scene.environment.exposure = v.clamp(0.05, 10.0);
            }
            if let Some(v) = show_grid {
                scene.environment.show_grid = v;
            }
            Ok(CommandResult {
                summary: "Updated environment settings".into(),
                ..Default::default()
            })
        }
        Command::ClearScene { reset_studio } => {
            let prev_ver = scene.version;
            *scene = if reset_studio {
                Scene::new_studio_default()
            } else {
                Scene::new_empty("Untitled")
            };
            scene.version = prev_ver.max(scene.version).wrapping_add(1);
            Ok(CommandResult {
                summary: if reset_studio {
                    "Reset to default studio scene".into()
                } else {
                    "Cleared scene".into()
                },
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::ReplaceMesh { entity_id, mesh } => {
            let had_mesh = scene
                .entities
                .get(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?
                .mesh_id
                .is_some();
            let mid = replace_entity_mesh(scene, entity_id, mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: if had_mesh {
                    format!("Updated mesh of entity #{entity_id}")
                } else {
                    format!("Replaced mesh on entity #{entity_id}")
                },
                ..Default::default()
            })
        }
        Command::MeshExtrude {
            entity_id,
            face_indices,
            normal_filter,
            min_dot,
            distance,
            direction,
        } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let he = HalfEdgeMesh::from_trimesh(&mesh, true);
            let faces = resolve_face_selection(&he, face_indices, normal_filter, min_dot);
            let out_he = he.extrude_faces(&faces, distance, direction.map(Vec3::from_array));
            let new_mesh = out_he.to_trimesh(true);
            let tris = new_mesh.triangle_count();
            let mid = replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!("Extruded {} face(s) on #{entity_id} -> {tris} tris", faces.len()),
                ..Default::default()
            })
        }
        Command::MeshInset {
            entity_id,
            face_indices,
            normal_filter,
            min_dot,
            thickness,
            depth,
        } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let he = HalfEdgeMesh::from_trimesh(&mesh, true);
            let faces = resolve_face_selection(&he, face_indices, normal_filter, min_dot);
            let out_he = he.inset_faces(&faces, thickness, depth);
            let new_mesh = out_he.to_trimesh(true);
            let tris = new_mesh.triangle_count();
            let mid = replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!("Inset {} face(s) on #{entity_id} -> {tris} tris", faces.len()),
                ..Default::default()
            })
        }
        Command::MeshBevel {
            entity_id,
            width,
            segments,
        } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let he = HalfEdgeMesh::from_trimesh(&mesh, true);
            let out_he = he.bevel(width, segments);
            let new_mesh = out_he.to_trimesh(segments <= 1);
            let tris = new_mesh.triangle_count();
            let mid = replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!("Beveled #{entity_id} (w={width:.3}, seg={segments}) -> {tris} tris"),
                ..Default::default()
            })
        }
        Command::MeshSubdivide {
            entity_id,
            iterations,
        } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let he = HalfEdgeMesh::from_trimesh(&mesh, true);
            let out_he = he.catmull_clark_subdivide(iterations);
            let new_mesh = out_he.to_trimesh(false);
            let tris = new_mesh.triangle_count();
            let mid = replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!("Catmull-Clark subdivided #{entity_id} x{iterations} -> {tris} tris"),
                ..Default::default()
            })
        }
        Command::MeshSmooth {
            entity_id,
            iterations,
            factor,
        } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let mut he = HalfEdgeMesh::from_trimesh(&mesh, false);
            he.taubin_smooth(iterations, factor);
            let new_mesh = he.to_trimesh(false);
            let mid = replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!("Smoothed #{entity_id} ({iterations} iterations)"),
                ..Default::default()
            })
        }
        Command::MeshMirror {
            entity_id,
            axis,
            keep_original,
        } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let he = HalfEdgeMesh::from_trimesh(&mesh, true);
            let mirrored = he.mirror(axis, keep_original);
            let new_mesh = mirrored.to_trimesh(true);
            let tris = new_mesh.triangle_count();
            let mid = replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!("Mirrored #{entity_id} across axis {axis} -> {tris} tris"),
                ..Default::default()
            })
        }
        Command::MeshBoolean {
            target_entity_id,
            cutter_entity_id,
            boolean_op,
            delete_cutter,
        } => {
            let target_mesh = get_entity_mesh_clone(scene, target_entity_id)?;
            let cutter_mesh = get_entity_mesh_clone(scene, cutter_entity_id)?;
            let target_world = scene.world_matrix(target_entity_id);
            let cutter_world = scene.world_matrix(cutter_entity_id);
            let target_inv = if target_world.determinant().abs() > 1e-8 {
                target_world.inverse()
            } else {
                bary_math::Mat4::IDENTITY
            };
            // Bring cutter into target's local space so result preserves target's transform cleanly
            let cutter_in_target = cutter_mesh.transformed(target_inv * cutter_world);
            let result = csg_boolean(&target_mesh, &cutter_in_target, boolean_op);
            let tris = result.triangle_count();
            let mid = replace_entity_mesh(scene, target_entity_id, result)?;
            if delete_cutter && cutter_entity_id != target_entity_id {
                let cutter_parent = scene.entities.get(&cutter_entity_id).and_then(|e| e.parent);
                for ent in scene.entities.values_mut() {
                    if ent.parent == Some(cutter_entity_id) {
                        ent.parent = cutter_parent;
                    }
                }
                scene.entities.remove(&cutter_entity_id);
            }
            Ok(CommandResult {
                entity_id: Some(target_entity_id),
                mesh_id: Some(mid),
                summary: format!("CSG {boolean_op:?} on #{target_entity_id} with #{cutter_entity_id} -> {tris} tris"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::SculptMesh { entity_id, stroke } => {
            let mut mesh = get_entity_mesh_clone(scene, entity_id)?;
            let res = apply_sculpt_stroke(&mut mesh, &stroke);
            let mid = replace_entity_mesh(scene, entity_id, mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!(
                    "Sculpt {:?} on #{entity_id}: {} verts in {:.2} ms",
                    stroke.brush, res.affected_vertices, res.stroke_ms
                ),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::SetGeoNodeGraph { entity_id, graph } => {
            if !scene.entities.contains_key(&entity_id) {
                return Err(SceneError::EntityNotFound(entity_id));
            }
            let evaluated = graph
                .evaluate()
                .map_err(|e| SceneError::InvalidArgument(e.to_string()))?;
            let tris = evaluated.triangle_count();
            let graph_name = graph.name.clone();
            if let Some(ent) = scene.entities.get_mut(&entity_id) {
                ent.geo_node_graph = Some(graph);
                ent.primitive = None;
            }
            let mid = replace_entity_mesh(scene, entity_id, evaluated)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!("Evaluated Geometry Node Graph '{graph_name}' on #{entity_id} -> {tris} tris"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::SetShaderNodeGraph { material_id, graph } => {
            let gname = graph.name.clone();
            let res = graph.resolution;
            scene.apply_shader_graph(material_id, graph)?;
            Ok(CommandResult {
                material_id: Some(material_id),
                summary: format!("Baked procedural Shader Graph '{gname}' ({res}x{res} Albedo+Normal+MR) onto material #{material_id}"),
                ..Default::default()
            })
        }
        Command::AnimAddKeyframe {
            target,
            time,
            value,
            interpolation,
        } => {
            scene.animation.add_keyframe(
                target,
                Keyframe {
                    time: time.max(0.0),
                    value,
                    interpolation,
                },
            );
            Ok(CommandResult {
                summary: format!("Inserted keyframe at t={time:.2}s ({:?})", interpolation),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::AnimSetTime { time } => {
            // Ensure rigged entities do not mutate a shared MeshId during skinning evaluation.
            let rigged_ids: Vec<EntityId> = scene
                .entities
                .values()
                .filter(|e| e.rig.is_some() && e.mesh_id.is_some())
                .map(|e| e.id)
                .collect();
            for eid in rigged_ids {
                let _ = ensure_unique_entity_mesh(scene, eid);
            }
            scene.evaluate_animation(time.max(0.0));
            Ok(CommandResult {
                summary: format!("Evaluated animation at t={time:.2}s"),
                ..Default::default()
            })
        }
        Command::AnimConfigure {
            fps,
            duration,
            looping,
        } => {
            if let Some(f) = fps {
                scene.animation.fps = f.clamp(1.0, 240.0);
            }
            if let Some(d) = duration {
                scene.animation.duration = d.max(0.1);
            }
            if let Some(l) = looping {
                scene.animation.looping = l;
            }
            Ok(CommandResult {
                summary: format!(
                    "Animation configured: {:.0} FPS, {:.2}s, loop={}",
                    scene.animation.fps, scene.animation.duration, scene.animation.looping
                ),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::RigAttachChain { entity_id, bones } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let bone_pts: Vec<(String, Vec3)> = bones
                .into_iter()
                .map(|(n, p)| (n, Vec3::from_array(p)))
                .collect();
            let count = bone_pts.len();
            let rig = SkeletonRig::auto_bind_chain(&mesh, &bone_pts);
            scene.entities.get_mut(&entity_id).unwrap().rig = Some(rig);
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Attached {count}-bone auto-weighted rig to entity #{entity_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::RigPoseBone {
            entity_id,
            bone_index,
            rotation_deg,
            translation,
        } => {
            {
                let ent = scene
                    .entities
                    .get_mut(&entity_id)
                    .ok_or(SceneError::EntityNotFound(entity_id))?;
                let rig = ent.rig.as_mut().ok_or_else(|| {
                    SceneError::InvalidArgument(format!("entity {entity_id} has no rig"))
                })?;
                let bone = rig.bones.get_mut(bone_index).ok_or_else(|| {
                    SceneError::InvalidArgument(format!("bone index {bone_index} out of bounds"))
                })?;
                if let Some(r) = rotation_deg {
                    bone.pose_rotation_deg = Vec3::from_array(r);
                }
                if let Some(t) = translation {
                    bone.pose_translation = Vec3::from_array(t);
                }
            }
            if scene
                .entities
                .get(&entity_id)
                .and_then(|e| e.mesh_id)
                .is_some()
            {
                ensure_unique_entity_mesh(scene, entity_id)?;
            }
            scene.update_skinned_mesh(entity_id);
            let mesh_id = scene.entities.get(&entity_id).and_then(|e| e.mesh_id);
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id,
                summary: format!("Posed bone [{bone_index}] on entity #{entity_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::PhysicsSetRigidBody { entity_id, body } => {
            let ent = scene
                .entities
                .get_mut(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            ent.rigid_body = body;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Updated RigidBody physics on entity #{entity_id}"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::PhysicsAttachCloth {
            entity_id,
            pinned_vertices,
            stiffness,
            wind,
        } => {
            let mid = ensure_unique_entity_mesh(scene, entity_id)?;
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let mut cloth = ClothState::from_mesh(&mesh, &pinned_vertices, stiffness);
            cloth.wind = wind;
            let n_constraints = cloth.constraints.len();
            scene.entities.get_mut(&entity_id).unwrap().cloth = Some(cloth);
            Ok(CommandResult {
                entity_id: Some(entity_id),
                mesh_id: Some(mid),
                summary: format!(
                    "Attached XPBD Cloth ({n_constraints} constraints) to entity #{entity_id}"
                ),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::PhysicsStep { steps, dt } => {
            let cloth_ids: Vec<EntityId> = scene
                .entities
                .values()
                .filter(|e| e.cloth.is_some() && e.mesh_id.is_some())
                .map(|e| e.id)
                .collect();
            for cid in cloth_ids {
                let _ = ensure_unique_entity_mesh(scene, cid);
            }
            let n = steps.clamp(1, 600);
            for _ in 0..n {
                scene.step_physics(dt);
            }
            Ok(CommandResult {
                summary: format!("Stepped physics simulation {n} steps (dt={dt:.4}s)"),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::PhysicsBakeToKeyframes { frames, fps } => {
            let cloth_ids: Vec<EntityId> = scene
                .entities
                .values()
                .filter(|e| e.cloth.is_some() && e.mesh_id.is_some())
                .map(|e| e.id)
                .collect();
            for cid in cloth_ids {
                let _ = ensure_unique_entity_mesh(scene, cid);
            }
            let n = frames.clamp(1, 600);
            let dt = 1.0 / fps.clamp(1.0, 120.0);
            scene.animation.fps = fps;
            scene.animation.duration = (n as f32) * dt;
            let dyn_ids: Vec<EntityId> = scene
                .entities
                .values()
                .filter(|e| e.rigid_body.is_some())
                .map(|e| e.id)
                .collect();
            for f in 0..=n {
                let t = f as f32 * dt;
                for &eid in &dyn_ids {
                    if let Some(ent) = scene.entities.get(&eid) {
                        let p = ent.transform.translation;
                        scene.animation.add_keyframe(
                            TrackTarget::EntityTranslation { entity_id: eid },
                            Keyframe {
                                time: t,
                                value: [p.x, p.y, p.z, 0.0],
                                interpolation: InterpolationMode::Linear,
                            },
                        );
                    }
                }
                if f < n {
                    scene.step_physics(dt);
                }
            }
            Ok(CommandResult {
                summary: format!(
                    "Baked {} frames @ {:.0} FPS for {} rigid bodies into animation tracks",
                    n,
                    fps,
                    dyn_ids.len()
                ),
                ..Default::default()
            })
        }
        Command::CreateCinemaAsset {
            name,
            asset,
            translation,
            rotation_deg,
            scale,
            material_id,
            parent,
            tags,
        } => {
            if let Some(pid) = parent
                && !scene.entities.contains_key(&pid) {
                    return Err(SceneError::EntityNotFound(pid));
                }
            if let Some(mid) = material_id
                && !scene.materials.contains_key(&mid) {
                    return Err(SceneError::MaterialNotFound(mid));
                }
            let mesh = asset.build();
            let mesh_id = scene.add_mesh(format!("{name}_Mesh"), mesh);
            let eid = scene.alloc_entity_id();
            let t_vec = validate_vec3_finite("translation", translation)?;
            let r_vec = validate_vec3_finite("rotation_deg", rotation_deg)?;
            let s_vec = validate_vec3_finite("scale", scale)?;
            let tr = Transform::from_euler_deg(t_vec, r_vec, s_vec);
            tr.validate().map_err(SceneError::InvalidTransform)?;
            scene.entities.insert(
                eid,
                Entity {
                    id: eid,
                    name: name.clone(),
                    parent,
                    transform: tr,
                    mesh_id: Some(mesh_id),
                    material_id,
                    primitive: None,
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
            Ok(CommandResult {
                entity_id: Some(eid),
                mesh_id: Some(mesh_id),
                summary: format!("Created cinema asset '{name}' (id={eid})"),
                ..Default::default()
            })
        }
        Command::CreateCinemaMaterial {
            name,
            preset,
            base_color,
            metallic,
            roughness,
            emissive,
            emissive_strength,
            ior,
            transmission,
            clearcoat,
            clearcoat_roughness,
            subsurface,
            subsurface_color,
            subsurface_radius,
            anisotropy,
            sheen,
            sheen_tint,
            absorption_color,
            absorption_distance,
            dispersion,
            procedural_surface,
        } => {
            let mut mat = match preset.as_deref() {
                Some(p) => PbrMaterial::cinema_preset(p, name.clone()),
                None => PbrMaterial::default_clay(MaterialId(0), name.clone()),
            };
            if let Some(v) = base_color { mat.base_color = v; }
            if let Some(v) = metallic { mat.metallic = v.clamp(0.0, 1.0); }
            if let Some(v) = roughness { mat.roughness = v.clamp(0.012, 1.0); }
            if let Some(v) = emissive { mat.emissive = v; }
            if let Some(v) = emissive_strength { mat.emissive_strength = v.max(0.0); }
            if let Some(v) = ior { mat.ior = v.clamp(1.01, 3.0); }
            if let Some(v) = transmission { mat.transmission = v.clamp(0.0, 1.0); }
            if let Some(v) = clearcoat { mat.clearcoat = v.clamp(0.0, 1.0); }
            if let Some(v) = clearcoat_roughness { mat.clearcoat_roughness = v.clamp(0.01, 0.8); }
            if let Some(v) = subsurface { mat.subsurface = v.clamp(0.0, 1.0); }
            if let Some(v) = subsurface_color { mat.subsurface_color = v; }
            if let Some(v) = subsurface_radius { mat.subsurface_radius = v; }
            if let Some(v) = anisotropy { mat.anisotropy = v.clamp(0.0, 0.98); }
            if let Some(v) = sheen { mat.sheen = v.clamp(0.0, 1.0); }
            if let Some(v) = sheen_tint { mat.sheen_tint = v; }
            if let Some(v) = absorption_color { mat.absorption_color = v; }
            if let Some(v) = absorption_distance { mat.absorption_distance = v.max(0.005); }
            if let Some(v) = dispersion { mat.dispersion = v.clamp(0.0, 0.2); }
            if let Some(ps) = procedural_surface { mat.procedural_surface = ps; }
            let id = scene.add_material(mat);
            Ok(CommandResult {
                material_id: Some(id),
                summary: format!("Created cinema material '{name}' (id={id})"),
                ..Default::default()
            })
        }
        Command::CreateAreaLight {
            name,
            is_disk,
            position,
            target,
            size,
            color,
            intensity,
            spread_deg,
            visible_to_camera,
        } => {
            let id = scene.alloc_light_id();
            let mut l = if is_disk {
                Light::disk_area(
                    id,
                    name.clone(),
                    Vec3::from_array(position),
                    Vec3::from_array(target),
                    size[0],
                    color,
                    intensity,
                    visible_to_camera,
                )
            } else {
                Light::rect_area(
                    id,
                    name.clone(),
                    Vec3::from_array(position),
                    Vec3::from_array(target),
                    size,
                    color,
                    intensity,
                    visible_to_camera,
                )
            };
            l.spread_deg = spread_deg.clamp(10.0, 180.0);
            scene.lights.insert(id, l);
            Ok(CommandResult {
                light_id: Some(id),
                summary: format!("Created physical area light '{name}' (id={id})"),
                ..Default::default()
            })
        }
        Command::SetCinemaEnvironment {
            sky_model,
            sun_elevation_deg,
            sun_azimuth_deg,
            turbidity,
            ozone,
            hdri_path,
            fog_density,
            fog_height_falloff,
            fog_anisotropy,
            fog_albedo,
            tone_mapper,
            exposure,
            ambient_intensity,
            bloom_intensity,
            bloom_threshold,
            vignette,
            chromatic_aberration,
            film_grain,
            bokeh_blades,
            shutter_angle,
        } => {
            let env = &mut scene.environment;
            if let Some(v) = sky_model { env.sky_model = v; }
            if let Some(v) = sun_elevation_deg { env.sun_elevation_deg = v.clamp(-10.0, 89.0); }
            if let Some(v) = sun_azimuth_deg { env.sun_azimuth_deg = v; }
            if let Some(v) = turbidity { env.turbidity = v.clamp(1.2, 10.0); }
            if let Some(v) = ozone { env.ozone = v.clamp(0.0, 3.0); }
            if let Some(v) = hdri_path { env.hdri_path = if v.is_empty() { None } else { Some(v) }; }
            if let Some(v) = fog_density { env.fog_density = v.max(0.0); }
            if let Some(v) = fog_height_falloff { env.fog_height_falloff = v.max(0.0); }
            if let Some(v) = fog_anisotropy { env.fog_anisotropy = v.clamp(-0.85, 0.88); }
            if let Some(v) = fog_albedo { env.fog_albedo = v; }
            if let Some(v) = tone_mapper { env.tone_mapper = v; }
            if let Some(v) = exposure { env.exposure = v.clamp(0.05, 10.0); }
            if let Some(v) = ambient_intensity { env.ambient_intensity = v.clamp(0.0, 5.0); }
            if let Some(v) = bloom_intensity { env.bloom_intensity = v.clamp(0.0, 2.0); }
            if let Some(v) = bloom_threshold { env.bloom_threshold = v.clamp(0.1, 20.0); }
            if let Some(v) = vignette { env.vignette = v.clamp(0.0, 1.0); }
            if let Some(v) = chromatic_aberration { env.chromatic_aberration = v.clamp(0.0, 0.02); }
            if let Some(v) = film_grain { env.film_grain = v.clamp(0.0, 0.25); }
            if let Some(v) = bokeh_blades { env.bokeh_blades = v; }
            if let Some(v) = shutter_angle {
                env.shutter_angle = if v > 1.0 { (v / 360.0).clamp(0.0, 1.0) } else { v.clamp(0.0, 1.0) };
            }
            Ok(CommandResult {
                summary: "Updated cinema environment, atmosphere & optics".into(),
                ..Default::default()
            })
        }
        #[cfg(feature = "full")]
        Command::ApplyLightingRig {
            preset,
            target,
            scale,
        } => {
            let tgt = Vec3::from_array(target);
            let s = scale.max(0.2);
            scene.lights.clear();
            let mut created = 0usize;
            match preset.as_str() {
                "luxury_studio" | "product_studio" => {
                    scene.environment.sky_model = SkyModel::StudioSoftboxDome;
                    scene.environment.sky_zenith = [0.16, 0.17, 0.20];
                    scene.environment.sky_horizon = [0.05, 0.055, 0.065];
                    scene.environment.ground_color = [0.02, 0.02, 0.025];
                    scene.environment.ambient_intensity = 0.22;
                    scene.environment.tone_mapper = ToneMapper::AgxPunchy;
                    scene.environment.exposure = 1.05;
                    scene.environment.bloom_intensity = 0.06;

                    let specs = [
                        ("KeySoftboxLeft", [-2.4, 2.2, 1.6], [1.4, 2.6], [1.0, 0.96, 0.90], 12.0, false),
                        ("RimStripRight", [2.3, 1.8, -0.8], [0.65, 2.8], [0.82, 0.90, 1.0], 18.0, false),
                        ("OverheadFillBox", [0.0, 3.6, 0.3], [2.8, 1.8], [1.0, 0.98, 0.95], 4.5, false),
                        ("WarmBackGlow", [-0.6, 0.9, -2.4], [1.4, 1.2], [1.0, 0.72, 0.42], 9.0, false),
                    ];
                    for (lname, off, sz, col, int, vis) in specs {
                        let id = scene.alloc_light_id();
                        let pos = tgt + Vec3::from_array(off) * s;
                        scene.lights.insert(
                            id,
                            Light::rect_area(id, lname, pos, tgt, [sz[0] * s, sz[1] * s], col, int, vis),
                        );
                        created += 1;
                    }
                }
                "golden_hour" | "archviz_sun" => {
                    scene.environment.sky_model = SkyModel::NishitaPhysical;
                    scene.environment.sun_elevation_deg = 19.0;
                    scene.environment.sun_azimuth_deg = 32.0;
                    scene.environment.turbidity = 3.2;
                    scene.environment.fog_density = 0.022;
                    scene.environment.fog_height_falloff = 0.22;
                    scene.environment.fog_anisotropy = 0.68;
                    scene.environment.tone_mapper = ToneMapper::AgxPunchy;
                    scene.environment.exposure = 1.0;
                    let sun_id = scene.alloc_light_id();
                    let elev = 19.0f32.to_radians();
                    let azim = 32.0f32.to_radians();
                    let to_sun = Vec3::new(-elev.cos() * azim.cos(), elev.sin(), elev.cos() * azim.sin()).normalize();
                    scene.lights.insert(
                        sun_id,
                        Light::directional(sun_id, "GoldenHourSun", -to_sun, [1.0, 0.84, 0.62], 8.5),
                    );
                    created += 1;
                }
                "rembrandt" => {
                    scene.environment.sky_model = SkyModel::BlackStudio;
                    scene.environment.tone_mapper = ToneMapper::AgxPunchy;
                    scene.environment.exposure = 1.1;
                    let k_id = scene.alloc_light_id();
                    scene.lights.insert(
                        k_id,
                        Light::disk_area(k_id, "RembrandtKey", tgt + Vec3::new(-2.2, 2.4, 2.0) * s, tgt, 1.3 * s, [1.0, 0.92, 0.80], 18.0, false),
                    );
                    let r_id = scene.alloc_light_id();
                    scene.lights.insert(
                        r_id,
                        Light::rect_area(r_id, "CoolBackRim", tgt + Vec3::new(2.0, 1.8, -2.2) * s, tgt, [0.8 * s, 2.0 * s], [0.65, 0.82, 1.0], 14.0, false),
                    );
                    created += 2;
                }
                _ => {
                    // neon_noir
                    scene.environment.sky_model = SkyModel::NightCityGlow;
                    scene.environment.fog_density = 0.026;
                    scene.environment.bloom_intensity = 0.14;
                    scene.environment.tone_mapper = ToneMapper::AgxPunchy;
                    let l1 = scene.alloc_light_id();
                    scene.lights.insert(
                        l1,
                        Light::rect_area(l1, "CyanNeonKey", tgt + Vec3::new(-3.0, 2.4, 1.5) * s, tgt, [1.8 * s, 0.7 * s], [0.1, 0.92, 1.0], 20.0, true),
                    );
                    let l2 = scene.alloc_light_id();
                    scene.lights.insert(
                        l2,
                        Light::rect_area(l2, "MagentaNeonRim", tgt + Vec3::new(3.0, 2.2, -1.2) * s, tgt, [1.6 * s, 0.8 * s], [1.0, 0.14, 0.58], 22.0, true),
                    );
                    created += 2;
                }
            }
            Ok(CommandResult {
                summary: format!("Applied '{preset}' cinema lighting rig ({created} physical lights)"),
                ..Default::default()
            })
        }
        #[cfg(not(feature = "full"))]
        _ => Err(SceneError::InvalidArgument(
            "this command requires `bary` or `bary-pro` (`full` feature)".into(),
        )),
    }
}

fn mesh_ref_count(scene: &Scene, mesh_id: MeshId) -> usize {
    scene
        .entities
        .values()
        .filter(|e| e.mesh_id == Some(mesh_id))
        .count()
}

/// Ensure `entity_id` exclusively owns its `MeshId` before in-place mesh mutation.
/// If the mesh is currently shared with sibling entities, performs Copy-on-Write by cloning
/// into a fresh `MeshId` and rebinding `entity_id`.
#[cfg(feature = "full")]
fn ensure_unique_entity_mesh(scene: &mut Scene, entity_id: EntityId) -> Result<MeshId, SceneError> {
    let (ent_name, mid) = {
        let ent = scene
            .entities
            .get(&entity_id)
            .ok_or(SceneError::EntityNotFound(entity_id))?;
        let mid = ent.mesh_id.ok_or_else(|| {
            SceneError::InvalidArgument(format!("entity {entity_id} has no mesh"))
        })?;
        (ent.name.clone(), mid)
    };
    if !scene.meshes.contains_key(&mid) {
        return Err(SceneError::MeshNotFound(mid));
    }
    if mesh_ref_count(scene, mid) > 1 {
        let cloned_mesh = scene.meshes[&mid].mesh.clone();
        let new_mid = scene.add_mesh(format!("{ent_name}_Mesh"), cloned_mesh);
        scene.entities.get_mut(&entity_id).unwrap().mesh_id = Some(new_mid);
        Ok(new_mid)
    } else {
        Ok(mid)
    }
}

fn get_entity_mesh_clone(scene: &Scene, entity_id: EntityId) -> Result<TriMesh, SceneError> {
    let ent = scene
        .entities
        .get(&entity_id)
        .ok_or(SceneError::EntityNotFound(entity_id))?;
    let mid = ent
        .mesh_id
        .ok_or_else(|| SceneError::InvalidArgument(format!("entity {entity_id} has no mesh")))?;
    let asset = scene
        .meshes
        .get(&mid)
        .ok_or(SceneError::MeshNotFound(mid))?;
    Ok(asset.mesh.clone())
}

/// Replace an entity's mesh with automatic Copy-on-Write protection:
/// if the entity's current `MeshId` is shared by sibling entities, allocates a fresh `MeshId`
/// so sibling meshes remain untouched; otherwise updates the owned `MeshAsset` in place.
fn replace_entity_mesh(
    scene: &mut Scene,
    entity_id: EntityId,
    mut mesh: TriMesh,
) -> Result<MeshId, SceneError> {
    let (ent_name, existing_mid) = {
        let ent = scene
            .entities
            .get(&entity_id)
            .ok_or(SceneError::EntityNotFound(entity_id))?;
        (ent.name.clone(), ent.mesh_id)
    };
    mesh.bump_generation();
    if let Some(mid) = existing_mid
        && scene.meshes.contains_key(&mid)
        && mesh_ref_count(scene, mid) <= 1
    {
        scene.meshes.get_mut(&mid).unwrap().mesh = mesh;
        return Ok(mid);
    }
    let mid = scene.add_mesh(format!("{ent_name}_Mesh"), mesh);
    scene.entities.get_mut(&entity_id).unwrap().mesh_id = Some(mid);
    Ok(mid)
}

fn resolve_face_selection(
    he: &HalfEdgeMesh,
    face_indices: Vec<usize>,
    normal_filter: Option<[f32; 3]>,
    min_dot: f32,
) -> Vec<usize> {
    if !face_indices.is_empty() {
        face_indices
    } else if let Some(dir) = normal_filter {
        he.select_faces_by_normal(Vec3::from_array(dir), min_dot)
    } else {
        (0..he.faces.len()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transactional_batch_rolls_back_on_error() {
        let mut engine = CommandEngine::studio_default();
        let initial_count = engine.scene().entities.len();
        let initial_ver = engine.scene().version;

        let res = engine.execute_batch(
            vec![
                Command::CreatePrimitive {
                    name: "ValidCube".into(),
                    primitive: PrimitiveSpec::Cube { size: [1.0; 3] },
                    translation: [0.0, 2.0, 0.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: None,
                    tags: vec![],
                    metadata: serde_json::Value::Null,
                },
                // Step 1 fails: nonexistent entity ID
                #[cfg(feature = "full")]
        Command::DeleteEntity {
                    entity_id: EntityId(999_999),
                    recursive: true,
                },
            ],
            "FailingBatch",
            CommandSource::Mcp,
            false,
        );

        assert!(matches!(res, Err(CommandError::BatchFailed { step: 1, .. })));
        assert_eq!(engine.scene().entities.len(), initial_count);
        assert_eq!(engine.scene().version, initial_ver);
        assert_eq!(engine.undo_depth(), 0);
    }

    #[test]
    fn dry_run_validates_without_mutating_and_undo_redo_works() {
        let mut engine = CommandEngine::studio_default();
        let initial_count = engine.scene().entities.len();

        let dry = engine
            .execute_batch(
                vec![Command::CreatePrimitive {
                    name: "DrySphere".into(),
                    primitive: PrimitiveSpec::UvSphere {
                        radius: 0.5,
                        segments: 16,
                        rings: 8,
                    },
                    translation: [1.0, 1.0, 1.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: None,
                    tags: vec![],
                    metadata: serde_json::Value::Null,
                }],
                "DryTest",
                CommandSource::Mcp,
                true,
            )
            .unwrap();
        assert!(dry.dry_run);
        assert_eq!(engine.scene().entities.len(), initial_count);

        // Real commit + undo + redo
        engine
            .execute(
                Command::CreatePrimitive {
                    name: "RealSphere".into(),
                    primitive: PrimitiveSpec::UvSphere {
                        radius: 0.5,
                        segments: 16,
                        rings: 8,
                    },
                    translation: [1.0, 1.0, 1.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: None,
                    tags: vec!["ai".into()],
                    metadata: serde_json::Value::Null,
                },
                CommandSource::Mcp,
            )
            .unwrap();
        assert_eq!(engine.scene().entities.len(), initial_count + 1);
        engine.undo(CommandSource::Ui).unwrap();
        assert_eq!(engine.scene().entities.len(), initial_count);
        engine.redo(CommandSource::Ui).unwrap();
        assert_eq!(engine.scene().entities.len(), initial_count + 1);
    }

    #[test]
    fn snapshot_and_project_file_roundtrip() {
        let mut engine = CommandEngine::studio_default();
        engine.create_snapshot("v1");
        let n1 = engine.scene().entities.len();

        engine
            .execute(Command::ClearScene { reset_studio: false }, CommandSource::Mcp)
            .unwrap();
        assert_eq!(engine.scene().entities.len(), 0);

        engine.restore_snapshot("v1", CommandSource::Mcp).unwrap();
        assert_eq!(engine.scene().entities.len(), n1);

        let tmp = std::env::temp_dir().join("bary_studio_test_roundtrip.barys");
        engine.save_project(&tmp).unwrap();
        let raw_saved = std::fs::read(&tmp).unwrap();
        // Verify compact binary .barys v3 magic header
        assert!(raw_saved.len() >= 8 && &raw_saved[..8] == b"BARYS3\0\0");
        let mut engine2 = CommandEngine::new(Scene::new_empty("Blank"));
        engine2.load_project(&tmp, CommandSource::System).unwrap();
        assert_eq!(engine2.scene().entities.len(), n1);

        // Verify 100% backward compatibility with legacy plain-JSON .barys files
        let legacy_json = serde_json::to_string(engine.scene()).unwrap();
        assert!(raw_saved.len() < legacy_json.len(), "gzip .barys must be smaller than plain JSON");
        std::fs::write(&tmp, legacy_json).unwrap();
        let mut engine3 = CommandEngine::new(Scene::new_empty("BlankLegacy"));
        engine3.load_project(&tmp, CommandSource::System).unwrap();
        assert_eq!(engine3.scene().entities.len(), n1);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn undo_history_cap_enforces_max_depth_and_resizing() {
        let mut engine = CommandEngine::with_max_history_depth(Scene::new_empty("CapTest"), 5);
        assert_eq!(engine.max_history_depth(), 5);

        for i in 0..12 {
            engine
                .execute(
                    Command::CreatePrimitive {
                        name: format!("Box_{i}"),
                        primitive: PrimitiveSpec::Cube { size: [1.0; 3] },
                        translation: [i as f32, 0.5, 0.0],
                        rotation_deg: [0.0; 3],
                        scale: [1.0; 3],
                        material_id: None,
                        parent: None,
                        tags: vec![],
                        metadata: serde_json::Value::Null,
                    },
                    CommandSource::Mcp,
                )
                .unwrap();
        }

        // 12 commands executed, undo stack strictly capped at 5
        assert_eq!(engine.scene().entities.len(), 12);
        assert_eq!(engine.undo_depth(), 5);

        // Shrinking cap immediately evicts older entries
        engine.set_max_history_depth(3);
        assert_eq!(engine.undo_depth(), 3);

        // Undo 3 times succeeds; 4th fails with NothingToUndo
        for _ in 0..3 {
            engine.undo(CommandSource::Mcp).unwrap();
        }
        assert!(matches!(
            engine.undo(CommandSource::Mcp),
            Err(CommandError::NothingToUndo)
        ));
        assert_eq!(engine.scene().entities.len(), 9);
    }

    #[test]
    fn parent_cycle_and_non_finite_transform_rejected_via_command_bus() {
        let mut engine = CommandEngine::new(Scene::new_empty("SafetyTest"));
        let make_box = |name: &str| Command::CreatePrimitive {
            name: name.into(),
            primitive: PrimitiveSpec::Cube { size: [1.0; 3] },
            translation: [0.0, 0.5, 0.0],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: None,
            parent: None,
            tags: vec![],
            metadata: serde_json::Value::Null,
        };
        let a = engine.execute(make_box("A"), CommandSource::Mcp).unwrap().entity_id.unwrap();
        let b = engine.execute(make_box("B"), CommandSource::Mcp).unwrap().entity_id.unwrap();
        let c = engine.execute(make_box("C"), CommandSource::Mcp).unwrap().entity_id.unwrap();

        // Self-parent rejected
        assert!(engine
            .execute(Command::SetParent { entity_id: a, parent: Some(a) }, CommandSource::Mcp)
            .is_err());

        // Nonexistent parent rejected
        assert!(engine
            .execute(
                Command::SetParent { entity_id: a, parent: Some(EntityId(777_777)) },
                CommandSource::Mcp
            )
            .is_err());

        // A -> B -> C valid, then A under B (2-node) and A under C (3-node) rejected
        engine.execute(Command::SetParent { entity_id: b, parent: Some(a) }, CommandSource::Mcp).unwrap();
        engine.execute(Command::SetParent { entity_id: c, parent: Some(b) }, CommandSource::Mcp).unwrap();
        assert!(engine
            .execute(Command::SetParent { entity_id: a, parent: Some(b) }, CommandSource::Mcp)
            .is_err());
        assert!(engine
            .execute(Command::SetParent { entity_id: a, parent: Some(c) }, CommandSource::Mcp)
            .is_err());

        // NaN translation and Inf scale rejected cleanly
        assert!(engine
            .execute(
                Command::TransformEntity {
                    entity_id: a,
                    translation: Some([f32::NAN, 0.0, 0.0]),
                    rotation_deg: None,
                    scale: None,
                    relative: false,
                },
                CommandSource::Mcp
            )
            .is_err());
        assert!(engine
            .execute(
                Command::TransformEntity {
                    entity_id: a,
                    translation: None,
                    rotation_deg: None,
                    scale: Some([1.0, f32::INFINITY, 1.0]),
                    relative: false,
                },
                CommandSource::Mcp
            )
            .is_err());
    }

    fn assert_scene_invariants(scene: &Scene) {
        for (&eid, ent) in &scene.entities {
            assert_eq!(ent.id, eid);
            assert!(
                ent.transform.is_finite(),
                "entity {eid} has non-finite transform: {:?}",
                ent.transform
            );
            if let Some(pid) = ent.parent {
                assert!(
                    scene.entities.contains_key(&pid),
                    "orphan entity {eid} references missing parent {pid}"
                );
            }
            if let Some(mid) = ent.mesh_id {
                assert!(
                    scene.meshes.contains_key(&mid),
                    "entity {eid} references missing mesh {mid}"
                );
            }
            if let Some(mat_id) = ent.material_id {
                assert!(
                    scene.materials.contains_key(&mat_id),
                    "entity {eid} references missing material {mat_id}"
                );
            }
            // Cycle check: walking parent chain must terminate with no repeated entity ID
            let mut visited = std::collections::HashSet::new();
            let mut cur = Some(eid);
            while let Some(id) = cur {
                assert!(
                    visited.insert(id),
                    "parent cycle detected involving entity {id}"
                );
                cur = scene.entities.get(&id).and_then(|e| e.parent);
            }
            assert!(scene.world_matrix(eid).is_finite());
        }
    }

    fn scene_fingerprint(scene: &Scene) -> String {
        // Canonical deterministic fingerprint capturing entity graph, transforms, parents, materials, and mesh geometry sizes
        let entities: Vec<serde_json::Value> = scene
            .entities
            .values()
            .map(|e| {
                let tri_count = e
                    .mesh_id
                    .and_then(|m| scene.meshes.get(&m))
                    .map(|a| a.mesh.triangle_count())
                    .unwrap_or(0);
                let vert_count = e
                    .mesh_id
                    .and_then(|m| scene.meshes.get(&m))
                    .map(|a| a.mesh.vertex_count())
                    .unwrap_or(0);
                serde_json::json!({
                    "id": e.id.0,
                    "name": e.name,
                    "parent": e.parent.map(|p| p.0),
                    "visible": e.visible,
                    "tags": e.tags,
                    "material_id": e.material_id.map(|m| m.0),
                    "tris": tri_count,
                    "verts": vert_count,
                    "t": e.transform.translation.to_array(),
                    "r": e.transform.rotation.to_array(),
                    "s": e.transform.scale.to_array(),
                })
            })
            .collect();
        let mats: Vec<serde_json::Value> = scene
            .materials
            .values()
            .map(|m| {
                serde_json::json!({
                    "id": m.id.0,
                    "name": m.name,
                    "base_color": m.base_color,
                    "metallic": m.metallic,
                    "roughness": m.roughness,
                })
            })
            .collect();
        serde_json::to_string(&serde_json::json!({
            "entities": entities,
            "materials": mats,
        }))
        .unwrap()
    }

    #[test]
    fn undo_redo_chaos_300_plus_mixed_commands_deterministic_no_orphans_or_cycles() {
        let max_depth = 64usize;
        let mut engine = CommandEngine::with_max_history_depth(Scene::new_empty("Chaos300"), max_depth);
        let mut rng: u64 = 0xBA27_1000_0001;
        let mut next_u64 = || -> u64 {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            rng >> 16
        };

        let mut executed = 0usize;
        let mut csg_count = 0usize;
        let mut reparent_count = 0usize;
        let mut delete_count = 0usize;
        let mut material_edit_count = 0usize;

        // Seed 6 initial entities and 3 materials so every op category activates immediately
        for i in 0..3u32 {
            engine
                .execute(
                    #[cfg(feature = "full")]
        Command::CreateMaterial {
                        name: format!("SeedMat_{i}"),
                        base_color: [0.2 + 0.25 * i as f32, 0.5, 0.8, 1.0],
                        metallic: 0.2 * i as f32,
                        roughness: 0.35,
                        emissive: [0.0; 3],
                        emissive_strength: 0.0,
                        ior: 1.5,
                        transmission: 0.0,
                        clearcoat: 0.0,
                    },
                    CommandSource::Mcp,
                )
                .unwrap();
            executed += 1;
        }
        for i in 0..6u32 {
            engine
                .execute(
                    Command::CreatePrimitive {
                        name: format!("SeedBox_{i}"),
                        primitive: PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
                        translation: [i as f32 * 0.45, 0.5, 0.0],
                        rotation_deg: [0.0; 3],
                        scale: [1.0; 3],
                        material_id: None,
                        parent: None,
                        tags: vec!["seed".into()],
                        metadata: serde_json::Value::Null,
                    },
                    CommandSource::Mcp,
                )
                .unwrap();
            executed += 1;
        }

        // Execute 320+ mixed commands (create, transform, reparent, CSG, material edit, delete)
        for step in 0..320usize {
            let entity_ids: Vec<EntityId> = engine.scene().entities.keys().copied().collect();
            let mat_ids: Vec<MaterialId> = engine.scene().materials.keys().copied().collect();
            let op_roll = (next_u64() % 100) as usize;

            let cmd = if entity_ids.len() < 4 || op_roll < 24 {
                let kind = next_u64() % 4;
                let prim = match kind {
                    0 => PrimitiveSpec::Cube { size: [0.8, 0.8, 0.8] },
                    1 => PrimitiveSpec::Cylinder { radius: 0.4, height: 1.0, segments: 12 },
                    2 => PrimitiveSpec::Cone { radius: 0.45, height: 0.9, segments: 12 },
                    _ => PrimitiveSpec::IcoSphere { radius: 0.45, subdivisions: 1 },
                };
                let tx = ((next_u64() % 40) as f32 - 20.0) * 0.12;
                let tz = ((next_u64() % 40) as f32 - 20.0) * 0.12;
                let mat = if mat_ids.is_empty() {
                    None
                } else {
                    Some(mat_ids[(next_u64() as usize) % mat_ids.len()])
                };
                Command::CreatePrimitive {
                    name: format!("Chaos_{step}"),
                    primitive: prim,
                    translation: [tx, 0.5, tz],
                    rotation_deg: [0.0, (next_u64() % 360) as f32, 0.0],
                    scale: [1.0, 1.0, 1.0],
                    material_id: mat,
                    parent: None,
                    tags: vec!["chaos".into()],
                    metadata: serde_json::Value::Null,
                }
            } else if op_roll < 46 {
                let eid = entity_ids[(next_u64() as usize) % entity_ids.len()];
                let dx = ((next_u64() % 20) as f32 - 10.0) * 0.08;
                let dz = ((next_u64() % 20) as f32 - 10.0) * 0.08;
                Command::TransformEntity {
                    entity_id: eid,
                    translation: Some([dx, 0.5, dz]),
                    rotation_deg: Some([0.0, (next_u64() % 180) as f32, 0.0]),
                    scale: Some([0.8 + ((next_u64() % 5) as f32) * 0.1; 3]),
                    relative: (next_u64() & 1) == 0,
                }
            } else if op_roll < 64 && entity_ids.len() >= 2 {
                let child = entity_ids[(next_u64() as usize) % entity_ids.len()];
                let parent = if (next_u64() % 4) == 0 {
                    None
                } else {
                    Some(entity_ids[(next_u64() as usize) % entity_ids.len()])
                };
                reparent_count += 1;
                Command::SetParent { entity_id: child, parent }
            } else if op_roll < 74 && entity_ids.len() >= 2 && csg_count < 18 {
                let a_idx = (next_u64() as usize) % entity_ids.len();
                let mut b_idx = (next_u64() as usize) % entity_ids.len();
                if b_idx == a_idx {
                    b_idx = (a_idx + 1) % entity_ids.len();
                }
                let a = entity_ids[a_idx];
                let b = entity_ids[b_idx];
                // Keep CSG triangle count bounded during chaos stress by choosing smaller meshes
                let a_tris = engine.scene().entities[&a]
                    .mesh_id
                    .and_then(|m| engine.scene().meshes.get(&m))
                    .map(|a| a.mesh.triangle_count())
                    .unwrap_or(0);
                let b_tris = engine.scene().entities[&b]
                    .mesh_id
                    .and_then(|m| engine.scene().meshes.get(&m))
                    .map(|a| a.mesh.triangle_count())
                    .unwrap_or(0);
                if a_tris > 0 && a_tris < 120 && b_tris > 0 && b_tris < 120 {
                    csg_count += 1;
                    let boolean_op = match next_u64() % 3 {
                        0 => BooleanOp::Union,
                        1 => BooleanOp::Difference,
                        _ => BooleanOp::Intersection,
                    };
                    Command::MeshBoolean {
                        target_entity_id: a,
                        cutter_entity_id: b,
                        boolean_op,
                        delete_cutter: (next_u64() & 1) == 1,
                    }
                } else {
                    Command::RenameEntity {
                        entity_id: a,
                        name: format!("Renamed_{step}"),
                    }
                }
            } else if op_roll < 86 && !mat_ids.is_empty() {
                material_edit_count += 1;
                let mid = mat_ids[(next_u64() as usize) % mat_ids.len()];
                if (next_u64() & 1) == 0 {
                    Command::UpdateMaterial {
                        material_id: mid,
                        name: None,
                        base_color: Some([
                            ((next_u64() % 100) as f32) / 100.0,
                            ((next_u64() % 100) as f32) / 100.0,
                            0.7,
                            1.0,
                        ]),
                        metallic: Some(((next_u64() % 100) as f32) / 100.0),
                        roughness: Some(0.1 + ((next_u64() % 80) as f32) / 100.0),
                        emissive: None,
                        emissive_strength: None,
                        ior: None,
                        transmission: None,
                        clearcoat: None,
                    }
                } else {
                    let eid = entity_ids[(next_u64() as usize) % entity_ids.len()];
                    Command::AssignMaterial { entity_id: eid, material_id: mid }
                }
            } else {
                delete_count += 1;
                let eid = entity_ids[(next_u64() as usize) % entity_ids.len()];
                #[cfg(feature = "full")]
        Command::DeleteEntity {
                    entity_id: eid,
                    recursive: (next_u64() & 1) == 0,
                }
            };

            // Cycle reparenting attempts cleanly fail; all valid commands commit
            if engine.execute(cmd, CommandSource::Mcp).is_ok() {
                executed += 1;
            }
            assert!(
                engine.undo_depth() <= max_depth,
                "undo_depth {} exceeded cap {max_depth}",
                engine.undo_depth()
            );
            if step % 16 == 0 {
                assert_scene_invariants(engine.scene());
            }
        }

        assert!(executed >= 300, "expected >=300 executed commands, got {executed}");
        assert!(csg_count >= 5, "expected CSG ops in mix, got {csg_count}");
        assert!(reparent_count >= 15, "expected reparent ops, got {reparent_count}");
        assert!(delete_count >= 15, "expected delete ops, got {delete_count}");
        assert!(material_edit_count >= 15, "expected material ops, got {material_edit_count}");
        assert_eq!(engine.undo_depth(), max_depth);
        assert_scene_invariants(engine.scene());

        // Capture full forward state, then run 2 complete undo-all -> redo-all cycles
        // verifying 100% step-by-step determinism, 0 orphans, 0 cycles!
        let top_fp = scene_fingerprint(engine.scene());
        let mut undo_fps = vec![top_fp.clone()];
        while engine.undo_depth() > 0 {
            engine.undo(CommandSource::Ui).unwrap();
            assert_scene_invariants(engine.scene());
            undo_fps.push(scene_fingerprint(engine.scene()));
        }
        assert_eq!(engine.undo_depth(), 0);
        assert_eq!(engine.redo_depth(), max_depth);

        // Redo all steps back to top -> must match exact reverse order of undo_fps
        let mut redo_step = undo_fps.len() - 1;
        while engine.redo_depth() > 0 {
            engine.redo(CommandSource::Ui).unwrap();
            redo_step -= 1;
            assert_scene_invariants(engine.scene());
            assert_eq!(
                scene_fingerprint(engine.scene()),
                undo_fps[redo_step],
                "non-deterministic state on redo pass #1 at index {redo_step}"
            );
        }
        assert_eq!(scene_fingerprint(engine.scene()), top_fp);

        // Second full undo + redo pass confirms repeatability
        let mut idx = 0usize;
        while engine.undo_depth() > 0 {
            engine.undo(CommandSource::Ui).unwrap();
            idx += 1;
            assert_eq!(scene_fingerprint(engine.scene()), undo_fps[idx]);
        }
        while engine.redo_depth() > 0 {
            engine.redo(CommandSource::Ui).unwrap();
        }
        assert_eq!(scene_fingerprint(engine.scene()), top_fp);
        assert_scene_invariants(engine.scene());
    }

    #[test]
    fn undo_redo_chaos_interleaved_batches_snapshots_and_new_branch_truncates_redo() {
        let mut engine = CommandEngine::studio_default();
        engine.create_snapshot("baseline");
        let base_fp = scene_fingerprint(engine.scene());

        for i in 0..10u32 {
            engine
                .execute_batch(
                    vec![
                        Command::CreatePrimitive {
                            name: format!("BatchCube_{i}"),
                            primitive: PrimitiveSpec::Cube { size: [0.5; 3] },
                            translation: [i as f32, 0.25, 0.0],
                            rotation_deg: [0.0; 3],
                            scale: [1.0; 3],
                            material_id: None,
                            parent: None,
                            tags: vec!["batch".into()],
                            metadata: serde_json::Value::Null,
                        },
                        Command::RenameEntity {
                            entity_id: EntityId(999_999), // forces atomic rollback on odd iterations
                            name: "Never".into(),
                        },
                    ],
                    "ShouldFail",
                    CommandSource::Mcp,
                    false,
                )
                .unwrap_err();
            assert_eq!(scene_fingerprint(engine.scene()), base_fp);
        }

        // Valid batches -> undo halfway -> execute new branch -> redo stack must clear to 0
        for i in 0..8u32 {
            engine
                .execute_batch(
                    vec![Command::CreatePrimitive {
                        name: format!("GoodBatch_{i}"),
                        primitive: PrimitiveSpec::Cube { size: [0.5; 3] },
                        translation: [i as f32, 0.25, 1.0],
                        rotation_deg: [0.0; 3],
                        scale: [1.0; 3],
                        material_id: None,
                        parent: None,
                        tags: vec![],
                        metadata: serde_json::Value::Null,
                    }],
                    format!("Batch_{i}"),
                    CommandSource::Mcp,
                    false,
                )
                .unwrap();
        }
        assert_eq!(engine.undo_depth(), 8);
        for _ in 0..4 {
            engine.undo(CommandSource::Ui).unwrap();
        }
        assert_eq!(engine.redo_depth(), 4);

        engine
            .execute(
                Command::CreatePrimitive {
                    name: "BranchFork".into(),
                    primitive: PrimitiveSpec::Cube { size: [0.5; 3] },
                    translation: [0.0, 2.0, 0.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: None,
                    tags: vec![],
                    metadata: serde_json::Value::Null,
                },
                CommandSource::Mcp,
            )
            .unwrap();
        assert_eq!(engine.redo_depth(), 0, "new command must clear redo stack");
        assert_scene_invariants(engine.scene());

        engine.restore_snapshot("baseline", CommandSource::Mcp).unwrap();
        assert_eq!(scene_fingerprint(engine.scene()), base_fp);
    }

    #[test]
    fn command_engine_max_history_depth_dynamic_resize_under_load() {
        let mut engine = CommandEngine::with_max_history_depth(Scene::new_empty("ResizeLoad"), 200);
        for i in 0..250u32 {
            engine
                .execute(
                    Command::CreatePrimitive {
                        name: format!("E_{i}"),
                        primitive: PrimitiveSpec::Cube { size: [0.2; 3] },
                        translation: [i as f32 * 0.25, 0.1, 0.0],
                        rotation_deg: [0.0; 3],
                        scale: [1.0; 3],
                        material_id: None,
                        parent: None,
                        tags: vec![],
                        metadata: serde_json::Value::Null,
                    },
                    CommandSource::Script,
                )
                .unwrap();
            assert!(engine.undo_depth() <= 200);
        }
        assert_eq!(engine.undo_depth(), 200);

        engine.set_max_history_depth(50);
        assert_eq!(engine.undo_depth(), 50);
        engine.set_max_history_depth(10);
        assert_eq!(engine.undo_depth(), 10);

        let top_fp = scene_fingerprint(engine.scene());
        for _ in 0..10 {
            engine.undo(CommandSource::Ui).unwrap();
        }
        assert!(matches!(engine.undo(CommandSource::Ui), Err(CommandError::NothingToUndo)));
        for _ in 0..10 {
            engine.redo(CommandSource::Ui).unwrap();
        }
        assert_eq!(scene_fingerprint(engine.scene()), top_fp);
        assert_scene_invariants(engine.scene());
    }

    #[test]
    fn command_engine_csg_delete_cutter_with_children_leaves_zero_orphans_and_undoes_cleanly() {
        let mut engine = CommandEngine::new(Scene::new_empty("CsgOrphanTest"));
        let make_cube = |name: &str, pos: [f32; 3]| Command::CreatePrimitive {
            name: name.into(),
            primitive: PrimitiveSpec::Cube { size: [1.0; 3] },
            translation: pos,
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: None,
            parent: None,
            tags: vec![],
            metadata: serde_json::Value::Null,
        };
        let target = engine.execute(make_cube("Target", [0.0, 0.5, 0.0]), CommandSource::Mcp).unwrap().entity_id.unwrap();
        let cutter = engine.execute(make_cube("Cutter", [0.4, 0.5, 0.0]), CommandSource::Mcp).unwrap().entity_id.unwrap();
        let child = engine.execute(make_cube("CutterChild", [0.0, 1.2, 0.0]), CommandSource::Mcp).unwrap().entity_id.unwrap();
        engine.execute(Command::SetParent { entity_id: child, parent: Some(cutter) }, CommandSource::Mcp).unwrap();

        let pre_csg_fp = scene_fingerprint(engine.scene());
        engine
            .execute(
                Command::MeshBoolean {
                    target_entity_id: target,
                    cutter_entity_id: cutter,
                    boolean_op: BooleanOp::Difference,
                    delete_cutter: true,
                },
                CommandSource::Mcp,
            )
            .unwrap();
        assert!(!engine.scene().entities.contains_key(&cutter));
        assert_eq!(engine.scene().entities[&child].parent, None, "child must be reparented cleanly, not orphaned");
        assert_scene_invariants(engine.scene());

        let post_csg_fp = scene_fingerprint(engine.scene());
        engine.undo(CommandSource::Ui).unwrap();
        assert_eq!(scene_fingerprint(engine.scene()), pre_csg_fp);
        engine.redo(CommandSource::Ui).unwrap();
        assert_eq!(scene_fingerprint(engine.scene()), post_csg_fp);
        assert_scene_invariants(engine.scene());
    }

    #[test]
    fn command_engine_rejects_non_finite_and_cycles_inside_batch_atomically() {
        let mut engine = CommandEngine::new(Scene::new_empty("BatchAtomic"));
        let a = engine
            .execute(
                Command::CreatePrimitive {
                    name: "NodeA".into(),
                    primitive: PrimitiveSpec::Cube { size: [1.0; 3] },
                    translation: [0.0, 0.5, 0.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: None,
                    tags: vec![],
                    metadata: serde_json::Value::Null,
                },
                CommandSource::Mcp,
            )
            .unwrap()
            .entity_id
            .unwrap();
        let b = engine
            .execute(
                Command::CreatePrimitive {
                    name: "NodeB".into(),
                    primitive: PrimitiveSpec::Cube { size: [1.0; 3] },
                    translation: [2.0, 0.5, 0.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: Some(a),
                    tags: vec![],
                    metadata: serde_json::Value::Null,
                },
                CommandSource::Mcp,
            )
            .unwrap()
            .entity_id
            .unwrap();

        let fp_before = scene_fingerprint(engine.scene());
        let ver_before = engine.scene().version;
        let depth_before = engine.undo_depth();

        // Batch containing valid rename + illegal cycle A -> B must roll back completely
        assert!(engine
            .execute_batch(
                vec![
                    Command::RenameEntity { entity_id: a, name: "ShouldRevert".into() },
                    Command::SetParent { entity_id: a, parent: Some(b) },
                ],
                "CyclicBatch",
                CommandSource::Mcp,
                false,
            )
            .is_err());

        // Batch containing valid rename + NaN translation must roll back completely
        assert!(engine
            .execute_batch(
                vec![
                    Command::RenameEntity { entity_id: b, name: "ShouldRevert2".into() },
                    Command::TransformEntity {
                        entity_id: b,
                        translation: Some([f32::NAN, 0.0, 0.0]),
                        rotation_deg: None,
                        scale: None,
                        relative: false,
                    },
                ],
                "NanBatch",
                CommandSource::Mcp,
                false,
            )
            .is_err());

        assert_eq!(scene_fingerprint(engine.scene()), fp_before);
        assert_eq!(engine.scene().version, ver_before);
        assert_eq!(engine.undo_depth(), depth_before);
    }

    #[test]
    fn duplicate_entity_shares_mesh_and_cow_isolates_destructive_edits() {
        use bary_geo::{BrushFalloff, SculptBrushKind, SculptStroke};

        let mut engine = CommandEngine::new(Scene::new_empty("CowDupTest"));
        let chair = engine
            .execute(
                Command::CreatePrimitive {
                    name: "Chair".into(),
                    primitive: PrimitiveSpec::UvSphere {
                        radius: 0.6,
                        segments: 24,
                        rings: 12,
                    },
                    translation: [0.0, 0.6, 0.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: None,
                    tags: vec!["furniture".into()],
                    metadata: serde_json::Value::Null,
                },
                CommandSource::Mcp,
            )
            .unwrap();
        let chair_id = chair.entity_id.unwrap();
        let orig_mesh_id = chair.mesh_id.unwrap();
        let orig_mesh_snapshot = engine.scene().meshes[&orig_mesh_id].mesh.clone();

        // Duplicate 100 times -> all 101 entities MUST share the single original MeshId!
        let mut dup_ids = Vec::with_capacity(100);
        for i in 0..100u32 {
            let dup = engine
                .execute(
                    #[cfg(feature = "full")]
        Command::DuplicateEntity {
                        entity_id: chair_id,
                        new_name: Some(format!("Chair_{i}")),
                        offset: [(i as f32 + 1.0) * 1.5, 0.0, 0.0],
                    },
                    CommandSource::Mcp,
                )
                .unwrap();
            assert_eq!(dup.mesh_id, Some(orig_mesh_id));
            dup_ids.push(dup.entity_id.unwrap());
        }
        assert_eq!(engine.scene().entities.len(), 101);
        assert_eq!(
            engine.scene().meshes.len(),
            1,
            "100 duplicates must share 1 MeshAsset instead of deep-copying 100x"
        );

        // 1) Destructive Sculpt on dup[0] -> CoW forks new MeshId; siblings remain untouched!
        let sculpt_res = engine
            .execute(
                Command::SculptMesh {
                    entity_id: dup_ids[0],
                    stroke: SculptStroke {
                        brush: SculptBrushKind::Inflate,
                        points: vec![[0.0, 0.6, 0.0]],
                        radius: 1.5,
                        strength: 0.25,
                        falloff: BrushFalloff::Smooth,
                        symmetry_x: false,
                        symmetry_y: false,
                        symmetry_z: false,
                        color: None,
                    },
                },
                CommandSource::Mcp,
            )
            .unwrap();
        let cow_sculpt_mid = engine.scene().entities[&dup_ids[0]].mesh_id.unwrap();
        assert_ne!(cow_sculpt_mid, orig_mesh_id, "CoW must allocate dedicated MeshId on sculpt");
        assert_eq!(sculpt_res.mesh_id, Some(cow_sculpt_mid));
        assert_eq!(engine.scene().entities[&chair_id].mesh_id, Some(orig_mesh_id));
        assert_eq!(engine.scene().entities[&dup_ids[1]].mesh_id, Some(orig_mesh_id));
        assert!(
            snapshot_pool::tri_mesh_geometry_eq(
                &engine.scene().meshes[&orig_mesh_id].mesh,
                &orig_mesh_snapshot
            ),
            "original shared mesh must be bit-identical after sibling sculpt"
        );

        // 2) Destructive CSG Boolean on dup[1] -> CoW forks new MeshId; siblings remain untouched!
        let cutter = engine
            .execute(
                Command::CreatePrimitive {
                    name: "Cutter".into(),
                    primitive: PrimitiveSpec::Cube { size: [0.7, 0.7, 0.7] },
                    translation: [3.2, 0.6, 0.0],
                    rotation_deg: [0.0; 3],
                    scale: [1.0; 3],
                    material_id: None,
                    parent: None,
                    tags: vec![],
                    metadata: serde_json::Value::Null,
                },
                CommandSource::Mcp,
            )
            .unwrap()
            .entity_id
            .unwrap();
        let csg_res = engine
            .execute(
                Command::MeshBoolean {
                    target_entity_id: dup_ids[1],
                    cutter_entity_id: cutter,
                    boolean_op: BooleanOp::Difference,
                    delete_cutter: true,
                },
                CommandSource::Mcp,
            )
            .unwrap();
        let cow_csg_mid = engine.scene().entities[&dup_ids[1]].mesh_id.unwrap();
        assert_ne!(cow_csg_mid, orig_mesh_id, "CoW must allocate dedicated MeshId on CSG");
        assert_eq!(csg_res.mesh_id, Some(cow_csg_mid));
        assert!(snapshot_pool::tri_mesh_geometry_eq(
            &engine.scene().meshes[&orig_mesh_id].mesh,
            &orig_mesh_snapshot
        ));

        // 3) ReplaceMesh on dup[2] -> CoW forks new MeshId; original + dup[3..100] untouched!
        let custom_box = PrimitiveSpec::Cube { size: [0.3, 0.3, 0.3] }.build();
        let rep_res = engine
            .execute(
                Command::ReplaceMesh {
                    entity_id: dup_ids[2],
                    mesh: custom_box,
                },
                CommandSource::Mcp,
            )
            .unwrap();
        let cow_rep_mid = engine.scene().entities[&dup_ids[2]].mesh_id.unwrap();
        assert_ne!(cow_rep_mid, orig_mesh_id);
        assert_eq!(rep_res.mesh_id, Some(cow_rep_mid));
        assert_eq!(engine.scene().meshes[&cow_rep_mid].mesh.triangle_count(), 12);
        assert!(snapshot_pool::tri_mesh_geometry_eq(
            &engine.scene().meshes[&orig_mesh_id].mesh,
            &orig_mesh_snapshot
        ));
        for &sib in &dup_ids[3..] {
            assert_eq!(engine.scene().entities[&sib].mesh_id, Some(orig_mesh_id));
        }

        // Undo the 4 operations (ReplaceMesh, CSG, CreateCutter, Sculpt) -> back to 1 shared mesh!
        for _ in 0..4 {
            engine.undo(CommandSource::Ui).unwrap();
        }
        assert_eq!(engine.scene().meshes.len(), 1);
        for &sib in &dup_ids {
            assert_eq!(engine.scene().entities[&sib].mesh_id, Some(orig_mesh_id));
        }
        assert!(snapshot_pool::tri_mesh_geometry_eq(
            &engine.scene().meshes[&orig_mesh_id].mesh,
            &orig_mesh_snapshot
        ));
    }

    #[test]
    fn undo_pool_deduplicates_50k_triangle_mesh_and_texture_across_150_edits() {
        use bary_scene::{TextureData, TextureId};

        let mut scene = Scene::new_empty("Heavy50kStress");
        // Add a real 256x256 RGBA8 texture (256 KB)
        let tex_pixels: Vec<u8> = (0..(256 * 256 * 4))
            .map(|i| ((i * 31 + 17) % 256) as u8)
            .collect();
        let tex_id = scene.add_texture(TextureData {
            id: TextureId(0),
            name: "HeavyAlbedo256".into(),
            width: 256,
            height: 256,
            srgb: true,
            pixels: tex_pixels.clone(),
            generation: 1,
        });
        let mat_id = *scene.materials.keys().next().unwrap();
        scene.materials.get_mut(&mat_id).unwrap().albedo_texture = Some(tex_id);

        // Polar caps use 1 tri/segment and interior bands use 2 tris/segment: 250 * (101 - 1) * 2 = 50,000 tris!
        let hero = scene.create_primitive_entity(
            "Hero50k",
            PrimitiveSpec::UvSphere {
                radius: 1.5,
                segments: 250,
                rings: 101,
            },
            Transform::IDENTITY,
            Some(mat_id),
            vec!["hero".into()],
        );
        let hero_mesh_id = scene.entities[&hero].mesh_id.unwrap();
        let tri_count = scene.meshes[&hero_mesh_id].mesh.triangle_count();
        assert_eq!(tri_count, 50_000, "expected exact 50,000 triangles");
        let initial_mesh = scene.meshes[&hero_mesh_id].mesh.clone();
        let initial_fp = scene_fingerprint(&scene);

        let mut engine = CommandEngine::new(scene);

        // Execute 150 alternating transform & material edits (zero mesh/texture mutations!)
        for step in 0..150u32 {
            let cmd = if step.is_multiple_of(2) {
                Command::TransformEntity {
                    entity_id: hero,
                    translation: Some([step as f32 * 0.05, 0.5, -(step as f32) * 0.02]),
                    rotation_deg: Some([0.0, (step as f32) * 2.0, 0.0]),
                    scale: None,
                    relative: false,
                }
            } else {
                Command::UpdateMaterial {
                    material_id: mat_id,
                    name: None,
                    base_color: Some([(step as f32) / 150.0, 0.4, 0.8, 1.0]),
                    metallic: Some((step as f32) / 150.0),
                    roughness: Some(0.15 + 0.5 * ((step as f32) / 150.0)),
                    emissive: None,
                    emissive_strength: None,
                    ior: None,
                    transmission: None,
                    clearcoat: None,
                }
            };
            engine.execute(cmd, CommandSource::Mcp).unwrap();
        }

        let stats = engine.history_pool_stats();
        assert_eq!(stats.undo_entries, 150);
        assert_eq!(
            stats.unique_meshes, 1,
            "undo pool MUST store only 1 shared 50k mesh copy across 150 edits, got {}",
            stats.unique_meshes
        );
        assert_eq!(stats.total_mesh_refs, 300);
        assert_eq!(
            stats.unique_textures, 1,
            "undo pool MUST store only 1 shared 256x256 texture across 150 edits, got {}",
            stats.unique_textures
        );
        assert_eq!(stats.total_texture_refs, 300);
        assert_eq!(
            stats.unshared_mesh_bytes_estimate,
            stats.unique_mesh_bytes * 300
        );
        assert_eq!(
            stats.unshared_texture_bytes_estimate,
            stats.unique_texture_bytes * 300
        );
        println!(
            "[METRIC] 50k-tri x 150 undo steps: unique_mesh_bytes={} vs unshared_estimate={} ({}x reduction), unique_tex_bytes={} vs unshared_tex={}",
            stats.unique_mesh_bytes,
            stats.unshared_mesh_bytes_estimate,
            stats.unshared_mesh_bytes_estimate / stats.unique_mesh_bytes.max(1),
            stats.unique_texture_bytes,
            stats.unshared_texture_bytes_estimate,
        );

        let final_fp = scene_fingerprint(engine.scene());

        // Full 150-step Undo -> exact initial state, exact mesh & texture bytes!
        for _ in 0..150 {
            engine.undo(CommandSource::Ui).unwrap();
        }
        assert_eq!(engine.undo_depth(), 0);
        assert_eq!(engine.redo_depth(), 150);
        assert_eq!(scene_fingerprint(engine.scene()), initial_fp);
        assert!(snapshot_pool::tri_mesh_geometry_eq(
            &engine.scene().meshes[&hero_mesh_id].mesh,
            &initial_mesh
        ));
        assert_eq!(engine.scene().textures[&tex_id].pixels, tex_pixels);

        // Full 150-step Redo -> exact final state!
        for _ in 0..150 {
            engine.redo(CommandSource::Ui).unwrap();
        }
        assert_eq!(engine.undo_depth(), 150);
        assert_eq!(engine.redo_depth(), 0);
        assert_eq!(scene_fingerprint(engine.scene()), final_fp);
        assert!(snapshot_pool::tri_mesh_geometry_eq(
            &engine.scene().meshes[&hero_mesh_id].mesh,
            &initial_mesh
        ));
    }

    #[test]
    fn compact_barys_deduplicates_identical_meshes_and_preserves_backward_compat() {

        let mut engine = CommandEngine::new(Scene::new_empty("CompactBarysTest"));
        // Create 40 separate entities with identical high-poly sphere meshes (40 distinct MeshIds!)
        let mut eids = Vec::with_capacity(40);
        for i in 0..40u32 {
            let res = engine
                .execute(
                    Command::CreatePrimitive {
                        name: format!("Sphere_{i}"),
                        primitive: PrimitiveSpec::UvSphere {
                            radius: 0.5,
                            segments: 40,
                            rings: 20,
                        },
                        translation: [i as f32 * 1.2, 0.5, 0.0],
                        rotation_deg: [0.0; 3],
                        scale: [1.0; 3],
                        material_id: None,
                        parent: None,
                        tags: vec!["instanced".into()],
                        metadata: serde_json::Value::Null,
                    },
                    CommandSource::Mcp,
                )
                .unwrap();
            eids.push(res.entity_id.unwrap());
        }
        assert_eq!(engine.scene().meshes.len(), 40);
        let orig_tris = engine.scene().total_triangles();
        let orig_fp = scene_fingerprint(engine.scene());

        // Compare plain JSON vs legacy un-deduplicated gzip(fast) vs new compact dedup gzip(default)
        let legacy_plain_json = serde_json::to_vec(engine.scene()).unwrap();
        let legacy_gzip_fast = {
            let mut gz = vec![0x1F, 0x8B, 0x08, 0, 0, 0, 0, 0, 0, 0xFF];
            gz.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(&legacy_plain_json, 1));
            gz.extend_from_slice(&0u32.to_le_bytes());
            gz.extend_from_slice(&(legacy_plain_json.len() as u32).to_le_bytes());
            gz
        };

        let tmp = std::env::temp_dir().join("bary_studio_compact_dedup_test.barys");
        engine.save_project(&tmp).unwrap();
        let compact_bytes = std::fs::read(&tmp).unwrap();
        assert!(compact_bytes.len() >= 8 && &compact_bytes[..8] == b"BARYS3\0\0");
        println!(
            "[METRIC] .barys v3 40x identical spheres: plain_json={} B, legacy_gz_fast={} B, binary_v3={} B ({:.1}x smaller than legacy gz, {:.1}x smaller than plain JSON)",
            legacy_plain_json.len(),
            legacy_gzip_fast.len(),
            compact_bytes.len(),
            legacy_gzip_fast.len() as f64 / compact_bytes.len() as f64,
            legacy_plain_json.len() as f64 / compact_bytes.len() as f64,
        );
        assert!(
            compact_bytes.len() * 5 < legacy_gzip_fast.len(),
            "compact dedup .barys ({}) must be >5x smaller than legacy un-dedup gzip ({})",
            compact_bytes.len(),
            legacy_gzip_fast.len()
        );

        // Load compact .barys -> all 40 entities restored identically, merged to 1 canonical MeshId!
        let mut loaded_compact = CommandEngine::new(Scene::new_empty("Blank"));
        loaded_compact.load_project(&tmp, CommandSource::System).unwrap();
        assert_eq!(loaded_compact.scene().entities.len(), 40);
        assert_eq!(loaded_compact.scene().meshes.len(), 1);
        assert_eq!(loaded_compact.scene().total_triangles(), orig_tris);
        assert_eq!(scene_fingerprint(loaded_compact.scene()), orig_fp);

        // CoW still isolates edits on entities loaded from a deduplicated .barys!
        let shared_mid = loaded_compact.scene().entities[&eids[0]].mesh_id.unwrap();
        loaded_compact
            .execute(
                Command::MeshSubdivide {
                    entity_id: eids[0],
                    iterations: 1,
                },
                CommandSource::Mcp,
            )
            .unwrap();
        assert_ne!(loaded_compact.scene().entities[&eids[0]].mesh_id, Some(shared_mid));
        assert_eq!(loaded_compact.scene().entities[&eids[1]].mesh_id, Some(shared_mid));

        // Backward compatibility: load legacy gzip(fast) .barys
        std::fs::write(&tmp, &legacy_gzip_fast).unwrap();
        let mut loaded_legacy_gz = CommandEngine::new(Scene::new_empty("BlankGz"));
        loaded_legacy_gz.load_project(&tmp, CommandSource::System).unwrap();
        assert_eq!(scene_fingerprint(loaded_legacy_gz.scene()), orig_fp);

        // Backward compatibility: load legacy plain-JSON .barys
        std::fs::write(&tmp, &legacy_plain_json).unwrap();
        let mut loaded_legacy_json = CommandEngine::new(Scene::new_empty("BlankJson"));
        loaded_legacy_json.load_project(&tmp, CommandSource::System).unwrap();
        assert_eq!(scene_fingerprint(loaded_legacy_json.scene()), orig_fp);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn execute_batch_json_symbolic_aliases_commit_undo_redo_dry_run_and_rollback() {
        use serde_json::json;

        let mut engine = CommandEngine::new(Scene::new_empty("AliasBatchTest"));
        let initial_fp = scene_fingerprint(engine.scene());
        let initial_ver = engine.scene().version;

        let batch_items = vec![
            json!({
                "op": "create_material",
                "name": "PolishedGold",
                "base_color": [0.98, 0.80, 0.32, 1.0],
                "metallic": 1.0,
                "roughness": 0.14,
                "as": "gold"
            }),
            json!({
                "op": "create_primitive",
                "name": "PedestalBase $99",
                "primitive": { "kind": "cube", "size": [2.0, 1.0, 2.0] },
                "translation": [0.0, 0.5, 0.0],
                "material_id": "$gold",
                "tags": ["$$literal_tag"],
                "as": "base"
            }),
            json!({
                "op": "create_primitive",
                "name": "GoldOrb",
                "primitive": { "kind": "uv_sphere", "radius": 0.4, "segments": 16, "rings": 8 },
                "translation": [0.0, 1.0, 0.0],
                "parent": "$base",
                "material_id": "$gold.material_id",
                "as": "orb"
            }),
            json!({
                "op": "transform_entity",
                "entity_id": "$base.entity_id",
                "translation": [4.0, 0.5, -2.0]
            }),
            json!({
                "op": "frame_targets",
                "entity_ids": ["$base", "$orb"]
            }),
        ];

        // 1. dry_run validates & resolves all aliases with ZERO scene mutation
        let dry = engine
            .execute_batch_json(&batch_items, CommandSource::Mcp, true)
            .expect("dry_run alias batch");
        assert!(dry.dry_run);
        assert_eq!(dry.steps_executed, 5);
        assert!(dry.aliases.contains_key("gold"));
        assert!(dry.aliases.contains_key("base"));
        assert!(dry.aliases.contains_key("orb"));
        assert!(dry.aliases["base"]["mesh_id"].as_u64().is_some());
        assert_eq!(scene_fingerprint(engine.scene()), initial_fp);
        assert_eq!(engine.scene().version, initial_ver);
        assert_eq!(engine.undo_depth(), 0);

        // 2. Real atomic commit
        let committed = engine
            .execute_batch_json_with_label(&batch_items, "Build Gold Pedestal", CommandSource::Mcp, false)
            .expect("commit alias batch");
        assert!(!committed.dry_run);
        assert_eq!(committed.steps_executed, 5);
        assert_eq!(engine.undo_depth(), 1, "entire batch must be 1 Undo step");

        let gold_id = MaterialId(committed.aliases["gold"]["material_id"].as_u64().unwrap());
        let base_id = EntityId(committed.aliases["base"]["entity_id"].as_u64().unwrap());
        let base_mesh_id = MeshId(committed.aliases["base"]["mesh_id"].as_u64().unwrap());
        let orb_id = EntityId(committed.aliases["orb"]["entity_id"].as_u64().unwrap());

        assert_eq!(engine.scene().entities[&base_id].name, "PedestalBase $99");
        assert_eq!(engine.scene().entities[&base_id].tags, vec!["$literal_tag"]);
        assert_eq!(engine.scene().entities[&base_id].material_id, Some(gold_id));
        assert_eq!(engine.scene().entities[&base_id].mesh_id, Some(base_mesh_id));
        assert_eq!(
            engine.scene().entities[&base_id].transform.translation,
            Vec3::new(4.0, 0.5, -2.0)
        );
        assert_eq!(engine.scene().entities[&orb_id].parent, Some(base_id));
        assert_eq!(engine.scene().entities[&orb_id].material_id, Some(gold_id));
        let orb_world = engine.scene().world_matrix(orb_id).transform_point3(Vec3::ZERO);
        assert!((orb_world - Vec3::new(4.0, 1.5, -2.0)).length() < 1e-4);

        // 3. Single-step Undo rolls back all 5 steps; Redo restores them identically
        let committed_fp = scene_fingerprint(engine.scene());
        engine.undo(CommandSource::Ui).unwrap();
        assert_eq!(scene_fingerprint(engine.scene()), initial_fp);
        assert_eq!(engine.scene().entities.len(), 0);
        engine.redo(CommandSource::Ui).unwrap();
        assert_eq!(scene_fingerprint(engine.scene()), committed_fp);

        // 4. Error rollback: unresolved `$missing_alias` at step 1 rolls back step 0 completely
        let ver_before_err = engine.scene().version;
        let depth_before_err = engine.undo_depth();
        let bad_batch = vec![
            json!({
                "op": "create_material",
                "name": "TempMatShouldRollback",
                "as": "temp_mat"
            }),
            json!({
                "op": "create_primitive",
                "name": "BadRefCube",
                "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] },
                "material_id": "$missing_alias"
            }),
        ];
        let err = engine
            .execute_batch_json(&bad_batch, CommandSource::Mcp, false)
            .unwrap_err();
        match err {
            CommandError::BatchFailed { step, message } => {
                assert_eq!(step, 1);
                assert!(
                    message.contains("$missing_alias"),
                    "error message must name missing alias: {message}"
                );
            }
            other => panic!("expected BatchFailed at step 1, got {other:?}"),
        }
        assert_eq!(scene_fingerprint(engine.scene()), committed_fp);
        assert_eq!(engine.scene().version, ver_before_err);
        assert_eq!(engine.undo_depth(), depth_before_err);

        // 5. Error rollback: invalid typed field `$base.material_id` on entity alias
        let bad_field_batch = vec![
            json!({
                "op": "create_primitive",
                "name": "BoxA",
                "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] },
                "as": "box_a"
            }),
            json!({
                "op": "assign_material",
                "entity_id": "$box_a",
                "material_id": "$box_a.material_id"
            }),
        ];
        let err2 = engine
            .execute_batch_json(&bad_field_batch, CommandSource::Mcp, false)
            .unwrap_err();
        assert!(matches!(
            err2,
            CommandError::BatchFailed { step: 1, ref message } if message.contains("material_id")
        ));
        assert_eq!(scene_fingerprint(engine.scene()), committed_fp);
        assert_eq!(engine.scene().version, ver_before_err);
    }

    #[test]
    fn execute_batch_json_all_id_types_nested_anim_tracks_and_pool_eviction() {
        use serde_json::json;

        let mut engine = CommandEngine::new(Scene::new_empty("AllAliasTypes"));
        let items = vec![
            json!({
                "op": "create_light",
                "name": "KeySun",
                "kind": "directional",
                "intensity": 4.0,
                "as": "sun"
            }),
            json!({
                "op": "update_light",
                "light_id": "$sun",
                "intensity": 6.5
            }),
            json!({
                "op": "create_camera",
                "name": "HeroCam",
                "position": [0.0, 2.0, 5.0],
                "target": [0.0, 0.5, 0.0],
                "set_active": true,
                "as": "cam"
            }),
            json!({
                "op": "update_camera",
                "camera_id": "$cam.camera_id",
                "fov_y_deg": 38.0
            }),
            json!({
                "op": "create_primitive",
                "name": "Actor",
                "primitive": { "kind": "cube", "size": [1.0, 1.0, 1.0] },
                "as": "actor"
            }),
            json!({
                "op": "duplicate_entity",
                "entity_id": "$actor",
                "new_name": "ActorClone",
                "offset": [2.0, 0.0, 0.0],
                "as": "actor_copy"
            }),
            json!({
                "op": "anim_add_keyframe",
                "target": { "kind": "entity_translation", "entity_id": "$actor" },
                "time": 1.0,
                "value": [1.0, 2.0, 3.0, 0.0]
            }),
            json!({
                "op": "anim_add_keyframe",
                "target": { "kind": "light_intensity", "light_id": "$sun.light_id" },
                "time": 1.0,
                "value": [9.0, 0.0, 0.0, 0.0]
            }),
            json!({
                "op": "anim_add_keyframe",
                "target": { "kind": "camera_position", "camera_id": "$cam" },
                "time": 1.0,
                "value": [1.0, 3.0, 6.0, 0.0]
            }),
        ];

        let out = engine
            .execute_batch_json(&items, CommandSource::Mcp, false)
            .expect("all alias types batch");
        assert_eq!(out.steps_executed, 9);

        let sun_id = LightId(out.aliases["sun"]["light_id"].as_u64().unwrap());
        let cam_id = CameraId(out.aliases["cam"]["camera_id"].as_u64().unwrap());
        let actor_id = EntityId(out.aliases["actor"]["entity_id"].as_u64().unwrap());
        let copy_id = EntityId(out.aliases["actor_copy"]["entity_id"].as_u64().unwrap());

        assert!((engine.scene().lights[&sun_id].intensity - 6.5).abs() < 1e-4);
        assert!((engine.scene().cameras[&cam_id].fov_y_deg - 38.0).abs() < 1e-4);
        assert_eq!(
            out.aliases["actor"]["mesh_id"],
            out.aliases["actor_copy"]["mesh_id"],
            "duplicated entity must share mesh_id"
        );
        assert_eq!(
            engine.scene().entities[&actor_id].mesh_id,
            engine.scene().entities[&copy_id].mesh_id
        );
        assert_eq!(engine.scene().animation.tracks.len(), 3);

        // Command with `"as"` that yields no bindable ID fails cleanly & rolls back atomically
        let fp_ok = scene_fingerprint(engine.scene());
        let bad = vec![
            json!({
                "op": "rename_entity",
                "entity_id": actor_id.0,
                "name": "ShouldRevert"
            }),
            json!({
                "op": "update_environment",
                "exposure": 2.0,
                "as": "bad_env"
            }),
        ];
        let err = engine
            .execute_batch_json(&bad, CommandSource::Mcp, false)
            .unwrap_err();
        assert!(matches!(err, CommandError::BatchFailed { step: 1, .. }));
        assert_eq!(scene_fingerprint(engine.scene()), fp_ok);

        // Evicting history drops weak pool references cleanly (zero memory leak!)
        assert!(engine.history_pool_stats().unique_meshes >= 1);
        engine.set_max_history_depth(0);
        assert_eq!(engine.undo_depth(), 0);
        assert_eq!(engine.history_pool_stats().unique_meshes, 0);
        assert_eq!(engine.history_pool_stats().unique_mesh_bytes, 0);
    }

    #[test]
    fn binary_barys_v3_saves_multi_texture_scene_fast_and_handles_corrupt_inputs() {
        use bary_scene::TextureData;
        use std::time::Instant;

        let mut scene = Scene::new_studio_default();
        // Attach 8 distinct 512x512 RGBA8 textures (8 MiB raw pixels)
        for t in 0..8u32 {
            let tid = scene.alloc_texture_id();
            let mut pixels = vec![0u8; 512 * 512 * 4];
            for y in 0..512usize {
                for x in 0..512usize {
                    let off = (y * 512 + x) * 4;
                    pixels[off] = ((x + t as usize * 31) & 0xFF) as u8;
                    pixels[off + 1] = ((y + t as usize * 17) & 0xFF) as u8;
                    pixels[off + 2] = (((x ^ y) + t as usize * 13) & 0xFF) as u8;
                    pixels[off + 3] = 255;
                }
            }
            scene.textures.insert(
                tid,
                TextureData {
                    id: tid,
                    name: format!("Tex_{t}"),
                    width: 512,
                    height: 512,
                    pixels,
                    srgb: t % 2 == 0,
                    generation: 1,
                },
            );
        }

        let engine = CommandEngine::new(scene);
        let tmp = std::env::temp_dir().join("bary_v3_heavy_textures.barys");
        let t0 = Instant::now();
        engine.save_project(&tmp).unwrap();
        let save_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let saved = std::fs::read(&tmp).unwrap();
        assert!(saved.starts_with(b"BARYS3\0\0"));

        let t1 = Instant::now();
        let mut loaded = CommandEngine::new(Scene::new_empty("Blank"));
        loaded.load_project(&tmp, CommandSource::System).unwrap();
        let load_ms = t1.elapsed().as_secs_f64() * 1000.0;
        println!(
            "[METRIC] .barys v3 (8x 512x512 RGBA8 = 8 MiB raw): size={} KiB, save={:.1} ms, load={:.1} ms",
            saved.len() / 1024,
            save_ms,
            load_ms
        );
        assert_eq!(loaded.scene().textures.len(), 8);
        for (tid, orig_tex) in &engine.scene().textures {
            let rt_tex = &loaded.scene().textures[tid];
            assert_eq!(rt_tex.width, orig_tex.width);
            assert_eq!(rt_tex.height, orig_tex.height);
            assert_eq!(rt_tex.srgb, orig_tex.srgb);
            assert_eq!(rt_tex.pixels, orig_tex.pixels);
        }

        // Corrupt / truncated v3 headers must error cleanly without panicking
        for bad in [&b"BARYS3\0\0"[..], &b"BARYS3\0\0\x01\x00\x00\x00\xff\xff\x00\x00"[..]] {
            assert!(snapshot_pool::deserialize_barys(bad).is_err());
        }
        let _ = std::fs::remove_file(&tmp);
    }
}
