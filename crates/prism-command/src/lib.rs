//! Deterministic, transactional Command Bus with atomic batch rollback,
//! Undo/Redo history, named checkpoints, and `.prism` project persistence.
//!
//! Both the interactive desktop UI and the native MCP AI server mutate scene state
//! exclusively through `CommandEngine`.

use prism_geo::{
    BooleanOp, ClothState, GeoNodeGraph, HalfEdgeMesh, PrimitiveSpec, RigidBodyState,
    SculptStroke, TriMesh, apply_sculpt_stroke, csg_boolean,
};
use prism_math::{Aabb, Transform, Vec3};
use prism_scene::{
    Camera, CameraId, Entity, EntityId, InterpolationMode, Keyframe, Light, LightId, LightKind,
    MaterialId, PbrMaterial, Scene, SceneError, ShaderNodeGraph, SkeletonRig, SpatialRelation,
    TrackTarget,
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

/// Every state mutation in Prism3D is represented as a serializable deterministic `Command`.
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

/// Owns the authoritative `Scene`, transactional Undo/Redo history, named checkpoints, and audit log.
pub struct CommandEngine {
    scene: Scene,
    undo_stack: VecDeque<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    snapshots: BTreeMap<String, Scene>,
    log: VecDeque<CommandLogEntry>,
    max_history: usize,
    next_log_seq: u64,
}

impl CommandEngine {
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            snapshots: BTreeMap::new(),
            log: VecDeque::new(),
            max_history: 120,
            next_log_seq: 1,
        }
    }

    pub fn studio_default() -> Self {
        Self::new(Scene::new_studio_default())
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
        self.undo_stack.push_back(entry);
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

    pub fn save_project(&self, path: impl AsRef<Path>) -> Result<(), CommandError> {
        let json = serde_json::to_string_pretty(&self.scene)?;
        if let Some(parent) = path.as_ref().parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(path, json)?;
        Ok(())
    }

    pub fn load_project(
        &mut self,
        path: impl AsRef<Path>,
        source: CommandSource,
    ) -> Result<(), CommandError> {
        let data = std::fs::read_to_string(path.as_ref())?;
        let loaded: Scene = serde_json::from_str(&data)?;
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
        if self.undo_stack.len() >= self.max_history {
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
    }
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
            if let Some(mid) = material_id {
                if !scene.materials.contains_key(&mid) {
                    return Err(SceneError::MaterialNotFound(mid));
                }
            }
            if let Some(pid) = parent {
                if !scene.entities.contains_key(&pid) {
                    return Err(SceneError::EntityNotFound(pid));
                }
            }
            let transform = Transform::from_euler_deg(
                Vec3::from_array(translation),
                Vec3::from_array(rotation_deg),
                Vec3::from_array(scale),
            );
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
            let ent = scene
                .entities
                .get_mut(&entity_id)
                .ok_or(SceneError::EntityNotFound(entity_id))?;
            if relative {
                if let Some(t) = translation {
                    ent.transform.translation += Vec3::from_array(t);
                }
                if let Some(r) = rotation_deg {
                    let cur = ent.transform.euler_deg();
                    ent.transform.set_euler_deg(cur + Vec3::from_array(r));
                }
                if let Some(s) = scale {
                    ent.transform.scale *= Vec3::from_array(s);
                }
            } else {
                if let Some(t) = translation {
                    ent.transform.translation = Vec3::from_array(t);
                }
                if let Some(r) = rotation_deg {
                    ent.transform.set_euler_deg(Vec3::from_array(r));
                }
                if let Some(s) = scale {
                    ent.transform.scale = Vec3::from_array(s);
                }
            }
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
            transform.translation += Vec3::from_array(offset);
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
            if !scene.entities.contains_key(&entity_id) {
                return Err(SceneError::EntityNotFound(entity_id));
            }
            if let Some(pid) = parent {
                if !scene.entities.contains_key(&pid) {
                    return Err(SceneError::EntityNotFound(pid));
                }
                if scene.would_create_cycle(entity_id, pid) {
                    return Err(SceneError::ParentCycle(entity_id, pid));
                }
            }
            scene.entities.get_mut(&entity_id).unwrap().parent = parent;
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
            let world_delta =
                scene.compute_relative_placement_delta(entity_id, target_id, relation, gap)?;
            let parent_inv = scene
                .entities
                .get(&entity_id)
                .and_then(|e| e.parent)
                .map(|pid| scene.world_matrix(pid).inverse())
                .unwrap_or(prism_math::Mat4::IDENTITY);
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
            if let Some(mid) = ent.mesh_id {
                if let Some(asset) = scene.meshes.get_mut(&mid) {
                    asset.mesh = mesh;
                    asset.mesh.bump_generation();
                    return Ok(CommandResult {
                        entity_id: Some(entity_id),
                        summary: format!("Updated mesh of entity #{entity_id}"),
                        ..Default::default()
                    });
                }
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
                prism_math::Mat4::IDENTITY
            };
            // Bring cutter into target's local space so result preserves target's transform cleanly
            let cutter_in_target = cutter_mesh.transformed(target_inv * cutter_world);
            let result = csg_boolean(&target_mesh, &cutter_in_target, boolean_op);
            let tris = result.triangle_count();
            replace_entity_mesh(scene, target_entity_id, result)?;
            if delete_cutter {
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
    if let Some(mid) = ent.mesh_id {
        if let Some(asset) = scene.meshes.get_mut(&mid) {
            asset.mesh = mesh;
            return Ok(());
        }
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

        let tmp = std::env::temp_dir().join("prism3d_test_roundtrip.prism");
        engine.save_project(&tmp).unwrap();
        let mut engine2 = CommandEngine::new(Scene::new_empty("Blank"));
        engine2.load_project(&tmp, CommandSource::System).unwrap();
        assert_eq!(engine2.scene().entities.len(), n1);
        let _ = std::fs::remove_file(&tmp);
    }
}
