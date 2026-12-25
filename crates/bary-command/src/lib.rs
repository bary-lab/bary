//! Deterministic, transactional Command Bus with atomic batch rollback,
//! Undo/Redo history, named checkpoints, and `.barys` project persistence.
//!
//! Both the interactive desktop UI and the native MCP AI server mutate scene state
//! exclusively through `CommandEngine`.

use bary_geo::{
    BooleanOp, CinemaAssetSpec, ClothState, GeoNodeGraph, HalfEdgeMesh, PrimitiveSpec,
    RigidBodyState, SculptStroke, TriMesh, apply_sculpt_stroke, csg_boolean,
};
use bary_math::{Aabb, Transform, Vec3};
use bary_scene::{
    Camera, CameraId, Entity, EntityId, InterpolationMode, Keyframe, Light, LightId, LightKind,
    MaterialId, PbrMaterial, ProceduralSurface, Scene, SceneError, ShaderNodeGraph, SkeletonRig,
    SkyModel, SpatialRelation, ToneMapper, TrackTarget,
};
use serde::{Deserialize, Serialize};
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
    before: Scene,
    after: Scene,
}

/// Default maximum undo/redo history entries to bound memory during long AI sessions.
pub const DEFAULT_MAX_HISTORY_DEPTH: usize = 200;

/// Owns the authoritative `Scene`, transactional Undo/Redo history, named checkpoints, and audit log.
pub struct CommandEngine {
    scene: Scene,
    undo_stack: VecDeque<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    snapshots: BTreeMap<String, Scene>,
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
        while self.undo_stack.len() > self.max_history_depth {
            self.undo_stack.pop_front();
        }
        if self.redo_stack.len() > self.max_history_depth {
            let excess = self.redo_stack.len() - self.max_history_depth;
            self.redo_stack.drain(0..excess);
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

    /// Replace the scene wholesale while pushing an undo record (e.g. after asset import or physics bake).
    pub fn commit_external_mutation(
        &mut self,
        label: impl Into<String>,
        source: CommandSource,
        mutator: impl FnOnce(&mut Scene) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let label = label.into();
        let before = self.scene.clone();
        let mut staged = self.scene.clone();
        mutator(&mut staged)?;
        staged.bump_version();
        let after = staged.clone();
        self.scene = staged;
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
        let before = self.scene.clone();
        let mut staged = self.scene.clone();
        let mut results = Vec::with_capacity(commands.len());

        for (step, cmd) in commands.into_iter().enumerate() {
            match apply_command(&mut staged, cmd) {
                Ok(res) => results.push(res),
                Err(err) => {
                    return Err(CommandError::BatchFailed {
                        step,
                        message: err.to_string(),
                    });
                }
            }
        }

        staged.bump_version();
        let steps_executed = results.len();
        let scene_version = staged.version;

        if !dry_run {
            let after = staged.clone();
            self.scene = staged;
            self.push_history(label.clone(), before, after);
            self.push_log(source, label.clone(), steps_executed);
        }

        Ok(BatchResult {
            dry_run,
            label,
            steps_executed,
            results,
            scene_version,
        })
    }

    pub fn undo(&mut self, source: CommandSource) -> Result<String, CommandError> {
        let entry = self
            .undo_stack
            .pop_back()
            .ok_or(CommandError::NothingToUndo)?;
        let label = entry.label.clone();
        self.scene = entry.before.clone();
        self.scene.bump_version();
        self.redo_stack.push(entry);
        self.push_log(source, format!("Undo: {label}"), 1);
        Ok(label)
    }

    pub fn redo(&mut self, source: CommandSource) -> Result<String, CommandError> {
        let entry = self.redo_stack.pop().ok_or(CommandError::NothingToRedo)?;
        let label = entry.label.clone();
        self.scene = entry.after.clone();
        self.scene.bump_version();
        if self.max_history_depth > 0 {
            while self.undo_stack.len() >= self.max_history_depth {
                self.undo_stack.pop_front();
            }
            self.undo_stack.push_back(entry);
        }
        self.push_log(source, format!("Redo: {label}"), 1);
        Ok(label)
    }

    pub fn create_snapshot(&mut self, name: impl Into<String>) -> String {
        let name = name.into();
        self.snapshots.insert(name.clone(), self.scene.clone());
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
        let before = self.scene.clone();
        self.scene = target;
        self.scene.bump_version();
        let after = self.scene.clone();
        self.push_history(format!("Restore snapshot '{name}'"), before, after);
        self.push_log(source, format!("Restore snapshot '{name}'"), 1);
        Ok(())
    }

    /// Save scene to a compact gzip-compressed `.barys` project file (~20-35x smaller than plain JSON!).
    pub fn save_project(&self, path: impl AsRef<Path>) -> Result<(), CommandError> {
        use flate2::{Compression, write::GzEncoder};
        use std::io::Write;

        let json_bytes = serde_json::to_vec(&self.scene)?;
        if let Some(parent) = path.as_ref().parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut encoder = GzEncoder::new(Vec::with_capacity(json_bytes.len() / 8), Compression::fast());
        encoder.write_all(&json_bytes)?;
        let compressed = encoder.finish()?;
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
        use flate2::read::GzDecoder;
        use std::io::Read;

        let raw = std::fs::read(path.as_ref())?;
        let loaded: Scene = if raw.len() >= 2 && raw[0] == 0x1F && raw[1] == 0x8B {
            let mut decoder = GzDecoder::new(raw.as_slice());
            let mut decoded = Vec::new();
            decoder.read_to_end(&mut decoded)?;
            serde_json::from_slice(&decoded)?
        } else {
            serde_json::from_slice(&raw)?
        };
        let before = self.scene.clone();
        self.scene = loaded;
        self.scene.bump_version();
        let after = self.scene.clone();
        let label = format!("Load project {}", path.as_ref().display());
        self.push_history(label.clone(), before, after);
        self.push_log(source, label, 1);
        Ok(())
    }

    fn push_history(&mut self, label: String, before: Scene, after: Scene) {
        if self.max_history_depth == 0 {
            self.undo_stack.clear();
            self.redo_stack.clear();
            return;
        }
        while self.undo_stack.len() >= self.max_history_depth {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(HistoryEntry {
            label,
            before,
            after,
        });
        self.redo_stack.clear();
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

fn command_label(cmd: &Command) -> String {
    match cmd {
        Command::CreatePrimitive { name, .. } => format!("Create {name}"),
        Command::TransformEntity { entity_id, .. } => format!("Transform #{entity_id}"),
        Command::DuplicateEntity { entity_id, .. } => format!("Duplicate #{entity_id}"),
        Command::DeleteEntity { entity_id, .. } => format!("Delete #{entity_id}"),
        Command::RenameEntity { entity_id, name } => format!("Rename #{entity_id} -> {name}"),
        Command::SetParent { entity_id, .. } => format!("Reparent #{entity_id}"),
        Command::SetTags { entity_id, .. } => format!("SetTags #{entity_id}"),
        Command::SetVisibility { entity_id, visible } => {
            format!("Visibility #{entity_id} = {visible}")
        }
        Command::PlaceRelative { entity_id, .. } => format!("PlaceRelative #{entity_id}"),
        Command::CreateMaterial { name, .. } => format!("CreateMaterial {name}"),
        Command::UpdateMaterial { material_id, .. } => format!("UpdateMaterial #{material_id}"),
        Command::AssignMaterial {
            entity_id,
            material_id,
        } => format!("AssignMaterial #{material_id} -> #{entity_id}"),
        Command::CreateLight { name, .. } => format!("CreateLight {name}"),
        Command::UpdateLight { light_id, .. } => format!("UpdateLight #{light_id}"),
        Command::DeleteLight { light_id } => format!("DeleteLight #{light_id}"),
        Command::CreateCamera { name, .. } => format!("CreateCamera {name}"),
        Command::UpdateCamera { .. } => "UpdateCamera".into(),
        Command::FrameTargets { .. } => "FrameTargets".into(),
        Command::UpdateEnvironment { .. } => "UpdateEnvironment".into(),
        Command::ClearScene { reset_studio } => {
            if *reset_studio {
                "Reset Studio Scene".into()
            } else {
                "Clear Scene".into()
            }
        }
        Command::ReplaceMesh { entity_id, .. } => format!("EditMesh #{entity_id}"),
        Command::MeshExtrude { entity_id, .. } => format!("Extrude #{entity_id}"),
        Command::MeshInset { entity_id, .. } => format!("Inset #{entity_id}"),
        Command::MeshBevel { entity_id, .. } => format!("Bevel #{entity_id}"),
        Command::MeshSubdivide { entity_id, .. } => format!("Subdivide #{entity_id}"),
        Command::MeshSmooth { entity_id, .. } => format!("Smooth #{entity_id}"),
        Command::MeshMirror { entity_id, .. } => format!("Mirror #{entity_id}"),
        Command::MeshBoolean { target_entity_id, boolean_op, .. } => {
            format!("Boolean({boolean_op:?}) #{target_entity_id}")
        }
        Command::SculptMesh { entity_id, stroke } => {
            format!("Sculpt({:?}) #{entity_id}", stroke.brush)
        }
        Command::SetGeoNodeGraph { entity_id, graph } => {
            format!("GeoNodes '{}' -> #{entity_id}", graph.name)
        }
        Command::SetShaderNodeGraph { material_id, graph } => {
            format!("ShaderNodes '{}' -> Mat #{material_id}", graph.name)
        }
        Command::AnimAddKeyframe { time, .. } => format!("AddKeyframe @{time:.2}s"),
        Command::AnimSetTime { time } => format!("Scrub @{time:.2}s"),
        Command::AnimConfigure { .. } => "ConfigureAnimation".into(),
        Command::RigAttachChain { entity_id, .. } => format!("AttachRig #{entity_id}"),
        Command::RigPoseBone { entity_id, bone_index, .. } => {
            format!("PoseBone #{entity_id}[{bone_index}]")
        }
        Command::PhysicsSetRigidBody { entity_id, .. } => format!("RigidBody #{entity_id}"),
        Command::PhysicsAttachCloth { entity_id, .. } => format!("AttachCloth #{entity_id}"),
        Command::PhysicsStep { steps, .. } => format!("PhysicsStep x{steps}"),
        Command::PhysicsBakeToKeyframes { frames, .. } => format!("BakePhysics {frames}f"),
        Command::CreateCinemaAsset { name, .. } => format!("CinemaAsset {name}"),
        Command::CreateCinemaMaterial { name, .. } => format!("CinemaMaterial {name}"),
        Command::CreateAreaLight { name, .. } => format!("AreaLight {name}"),
        Command::SetCinemaEnvironment { .. } => "SetCinemaEnvironment".into(),
        Command::ApplyLightingRig { preset, .. } => format!("LightingRig({preset})"),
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
            if let Some(ent) = scene.entities.get_mut(&id) {
                ent.parent = parent;
                ent.metadata = metadata;
            }
            Ok(CommandResult {
                entity_id: Some(id),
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
            let new_mesh_id = if let Some(mid) = src.mesh_id {
                let asset = scene
                    .meshes
                    .get(&mid)
                    .cloned()
                    .ok_or(SceneError::MeshNotFound(mid))?;
                Some(scene.add_mesh(format!("{}_Copy", asset.name), asset.mesh))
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
                    mesh_id: new_mesh_id,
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
                summary: format!("Duplicated #{entity_id} as '{name}' (id={id})"),
                ..Default::default()
            })
        }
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
                    near: 0.05,
                    far: 500.0,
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
            *scene = if reset_studio {
                Scene::new_studio_default()
            } else {
                Scene::new_empty("Untitled")
            };
            Ok(CommandResult {
                summary: if reset_studio {
                    "Reset to default studio scene".into()
                } else {
                    "Cleared scene".into()
                },
                ..Default::default()
            })
        }
        Command::ReplaceMesh { entity_id, mesh } => {
            let ent = scene
                .entities
                .get(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            if let Some(mid) = ent.mesh_id
                && let Some(asset) = scene.meshes.get_mut(&mid) {
                    asset.mesh = mesh;
                    asset.mesh.bump_generation();
                    return Ok(CommandResult {
                        entity_id: Some(entity_id),
                        summary: format!("Updated mesh of entity #{entity_id}"),
                        ..Default::default()
                    });
                }
            let name = ent.name.clone();
            let mid = scene.add_mesh(format!("{name}_Mesh"), mesh);
            scene.entities.get_mut(&entity_id).unwrap().mesh_id = Some(mid);
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Replaced mesh on entity #{entity_id}"),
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
            replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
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
            replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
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
            replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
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
            replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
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
            replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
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
            replace_entity_mesh(scene, entity_id, new_mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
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
            replace_entity_mesh(scene, target_entity_id, result)?;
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
                summary: format!("CSG {boolean_op:?} on #{target_entity_id} with #{cutter_entity_id} -> {tris} tris"),
                ..Default::default()
            })
        }
        Command::SculptMesh { entity_id, stroke } => {
            let mut mesh = get_entity_mesh_clone(scene, entity_id)?;
            let res = apply_sculpt_stroke(&mut mesh, &stroke);
            replace_entity_mesh(scene, entity_id, mesh)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!(
                    "Sculpt {:?} on #{entity_id}: {} verts in {:.2} ms",
                    stroke.brush, res.affected_vertices, res.stroke_ms
                ),
                ..Default::default()
            })
        }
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
            replace_entity_mesh(scene, entity_id, evaluated)?;
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Evaluated Geometry Node Graph '{graph_name}' on #{entity_id} -> {tris} tris"),
                ..Default::default()
            })
        }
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
        Command::AnimSetTime { time } => {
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
        Command::RigPoseBone {
            entity_id,
            bone_index,
            rotation_deg,
            translation,
        } => {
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
            scene.update_skinned_mesh(entity_id);
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!("Posed bone [{bone_index}] on entity #{entity_id}"),
                ..Default::default()
            })
        }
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
        Command::PhysicsAttachCloth {
            entity_id,
            pinned_vertices,
            stiffness,
            wind,
        } => {
            let mesh = get_entity_mesh_clone(scene, entity_id)?;
            let mut cloth = ClothState::from_mesh(&mesh, &pinned_vertices, stiffness);
            cloth.wind = wind;
            let n_constraints = cloth.constraints.len();
            scene.entities.get_mut(&entity_id).unwrap().cloth = Some(cloth);
            Ok(CommandResult {
                entity_id: Some(entity_id),
                summary: format!(
                    "Attached XPBD Cloth ({n_constraints} constraints) to entity #{entity_id}"
                ),
                ..Default::default()
            })
        }
        Command::PhysicsStep { steps, dt } => {
            let n = steps.clamp(1, 600);
            for _ in 0..n {
                scene.step_physics(dt);
            }
            Ok(CommandResult {
                summary: format!("Stepped physics simulation {n} steps (dt={dt:.4}s)"),
                ..Default::default()
            })
        }
        Command::PhysicsBakeToKeyframes { frames, fps } => {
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
            if let Some(v) = shutter_angle { env.shutter_angle = v.clamp(0.0, 1.0); }
            Ok(CommandResult {
                summary: "Updated cinema environment, atmosphere & optics".into(),
                ..Default::default()
            })
        }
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
                    let to_sun = Vec3::new(elev.cos() * azim.cos(), elev.sin(), elev.cos() * azim.sin()).normalize();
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

fn replace_entity_mesh(
    scene: &mut Scene,
    entity_id: EntityId,
    mut mesh: TriMesh,
) -> Result<(), SceneError> {
    let ent = scene
        .entities
        .get(&entity_id)
        .ok_or(SceneError::EntityNotFound(entity_id))?;
    mesh.bump_generation();
    if let Some(mid) = ent.mesh_id
        && let Some(asset) = scene.meshes.get_mut(&mid) {
            asset.mesh = mesh;
            return Ok(());
        }
    let name = ent.name.clone();
    let mid = scene.add_mesh(format!("{name}_Mesh"), mesh);
    scene.entities.get_mut(&entity_id).unwrap().mesh_id = Some(mid);
    Ok(())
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
        // Verify compact gzip-compressed .barys v2 magic header
        assert!(raw_saved.len() >= 2 && raw_saved[0] == 0x1F && raw_saved[1] == 0x8B);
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
}
