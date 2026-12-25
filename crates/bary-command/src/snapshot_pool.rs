//! Content-addressed deduplication pool, compact Undo/Redo scene snapshots,
//! and shared-mesh `.barys` project serialization.
//!
//! Avoids deep-cloning large `TriMesh` geometry and RGBA8 `TextureData` buffers across
//! 200-step Undo/Redo histories, named checkpoints, and `.barys` saves without altering
//! `bary_scene::Scene`'s public types.

use crate::CommandError;
use bary_geo::{TriMesh, Vertex};
use bary_scene::{
    AnimationState, Camera, CameraId, Entity, EntityId, EnvironmentSettings, Light, LightId,
    MaterialId, MeshAsset, MeshId, PbrMaterial, Scene, TextureData, TextureId, TrackTarget,
};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::sync::{Arc, Weak};

const FX_K: u64 = 0x517c_c1b7_2722_0a95;

#[inline]
fn fx_mix(mut h: u64, v: u64) -> u64 {
    h = h.rotate_left(5) ^ v;
    h.wrapping_mul(FX_K)
}

#[inline]
fn pack_f32_pair(a: f32, b: f32) -> u64 {
    (a.to_bits() as u64) | ((b.to_bits() as u64) << 32)
}

#[inline]
fn hash_vertex(mut h: u64, v: &Vertex) -> u64 {
    h = fx_mix(h, pack_f32_pair(v.position[0], v.position[1]));
    h = fx_mix(h, pack_f32_pair(v.position[2], v.normal[0]));
    h = fx_mix(h, pack_f32_pair(v.normal[1], v.normal[2]));
    h = fx_mix(h, pack_f32_pair(v.tangent[0], v.tangent[1]));
    h = fx_mix(h, pack_f32_pair(v.tangent[2], v.tangent[3]));
    h = fx_mix(h, pack_f32_pair(v.uv[0], v.uv[1]));
    h = fx_mix(h, pack_f32_pair(v.color[0], v.color[1]));
    fx_mix(h, pack_f32_pair(v.color[2], v.color[3]))
}

#[inline]
fn vertex_bits_eq(a: &Vertex, b: &Vertex) -> bool {
    a.position[0].to_bits() == b.position[0].to_bits()
        && a.position[1].to_bits() == b.position[1].to_bits()
        && a.position[2].to_bits() == b.position[2].to_bits()
        && a.normal[0].to_bits() == b.normal[0].to_bits()
        && a.normal[1].to_bits() == b.normal[1].to_bits()
        && a.normal[2].to_bits() == b.normal[2].to_bits()
        && a.tangent[0].to_bits() == b.tangent[0].to_bits()
        && a.tangent[1].to_bits() == b.tangent[1].to_bits()
        && a.tangent[2].to_bits() == b.tangent[2].to_bits()
        && a.tangent[3].to_bits() == b.tangent[3].to_bits()
        && a.uv[0].to_bits() == b.uv[0].to_bits()
        && a.uv[1].to_bits() == b.uv[1].to_bits()
        && a.color[0].to_bits() == b.color[0].to_bits()
        && a.color[1].to_bits() == b.color[1].to_bits()
        && a.color[2].to_bits() == b.color[2].to_bits()
        && a.color[3].to_bits() == b.color[3].to_bits()
}

fn hash_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    h = fx_mix(h, bytes.len() as u64);
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        let word = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        h = fx_mix(h, word);
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rem.len()].copy_from_slice(rem);
        h = fx_mix(h, u64::from_le_bytes(tail));
    }
    h
}

fn hash_trimesh_geometry(mesh: &TriMesh) -> u64 {
    let mut h = fx_mix(0xcbf2_9ce4_8422_2325, mesh.vertices.len() as u64);
    h = fx_mix(h, mesh.indices.len() as u64);
    for v in &mesh.vertices {
        h = hash_vertex(h, v);
    }
    let mut pairs = mesh.indices.chunks_exact(2);
    for p in &mut pairs {
        h = fx_mix(h, (p[0] as u64) | ((p[1] as u64) << 32));
    }
    if let Some(&last) = pairs.remainder().first() {
        h = fx_mix(h, last as u64);
    }
    h
}

pub(crate) fn tri_mesh_geometry_eq(a: &TriMesh, b: &TriMesh) -> bool {
    a.vertices.len() == b.vertices.len()
        && a.indices == b.indices
        && a.vertices
            .iter()
            .zip(&b.vertices)
            .all(|(va, vb)| vertex_bits_eq(va, vb))
}

fn tri_mesh_exact_eq(a: &TriMesh, b: &TriMesh) -> bool {
    a.generation == b.generation && tri_mesh_geometry_eq(a, b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MeshKey {
    vertex_count: usize,
    index_count: usize,
    generation: u64,
    content_hash: u64,
}

impl MeshKey {
    fn from_mesh(mesh: &TriMesh) -> Self {
        Self {
            vertex_count: mesh.vertices.len(),
            index_count: mesh.indices.len(),
            generation: mesh.generation,
            content_hash: hash_trimesh_geometry(mesh),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct TextureKey {
    id: u64,
    width: u32,
    height: u32,
    srgb: bool,
    generation: u64,
    pixel_len: usize,
    content_hash: u64,
}

impl TextureKey {
    fn from_texture(tex: &TextureData) -> Self {
        let mut h = hash_bytes(0xcbf2_9ce4_8422_2325, tex.name.as_bytes());
        h = hash_bytes(h, &tex.pixels);
        Self {
            id: tex.id.0,
            width: tex.width,
            height: tex.height,
            srgb: tex.srgb,
            generation: tex.generation,
            pixel_len: tex.pixels.len(),
            content_hash: h,
        }
    }
}

fn texture_exact_eq(a: &TextureData, b: &TextureData) -> bool {
    a.id == b.id
        && a.width == b.width
        && a.height == b.height
        && a.srgb == b.srgb
        && a.generation == b.generation
        && a.name == b.name
        && a.pixels == b.pixels
}

/// Content-addressed weak-reference deduplication pool for `TriMesh` and `TextureData`.
///
/// Evicted history entries automatically drop their `Arc` references; dead `Weak` slots
/// are pruned incrementally so unused assets never leak memory.
#[derive(Default)]
pub(crate) struct AssetPool {
    meshes: HashMap<MeshKey, Vec<Weak<TriMesh>>>,
    textures: HashMap<TextureKey, Vec<Weak<TextureData>>>,
}

impl AssetPool {
    pub(crate) fn intern_mesh(&mut self, mesh: &TriMesh) -> Arc<TriMesh> {
        let key = MeshKey::from_mesh(mesh);
        let bucket = self.meshes.entry(key).or_default();
        let mut found: Option<Arc<TriMesh>> = None;
        bucket.retain(|weak| {
            if let Some(arc) = weak.upgrade() {
                if found.is_none() && tri_mesh_exact_eq(&arc, mesh) {
                    found = Some(arc);
                }
                true
            } else {
                false
            }
        });
        if let Some(existing) = found {
            return existing;
        }
        let fresh = Arc::new(mesh.clone());
        bucket.push(Arc::downgrade(&fresh));
        fresh
    }

    pub(crate) fn intern_texture(&mut self, tex: &TextureData) -> Arc<TextureData> {
        let key = TextureKey::from_texture(tex);
        let bucket = self.textures.entry(key).or_default();
        let mut found: Option<Arc<TextureData>> = None;
        bucket.retain(|weak| {
            if let Some(arc) = weak.upgrade() {
                if found.is_none() && texture_exact_eq(&arc, tex) {
                    found = Some(arc);
                }
                true
            } else {
                false
            }
        });
        if let Some(existing) = found {
            return existing;
        }
        let fresh = Arc::new(tex.clone());
        bucket.push(Arc::downgrade(&fresh));
        fresh
    }

    /// Prune expired weak handles after history eviction or truncation.
    pub(crate) fn sweep_dead(&mut self) {
        self.meshes.retain(|_, bucket| {
            bucket.retain(|w| w.strong_count() > 0);
            !bucket.is_empty()
        });
        self.textures.retain(|_, bucket| {
            bucket.retain(|w| w.strong_count() > 0);
            !bucket.is_empty()
        });
    }
}

/// Lightweight scene snapshot that shares immutable `Arc<TriMesh>` and `Arc<TextureData>` payloads.
#[derive(Clone)]
pub(crate) struct CompactSceneSnapshot {
    name: String,
    entities: BTreeMap<EntityId, Entity>,
    meshes: BTreeMap<MeshId, (String, Arc<TriMesh>)>,
    materials: BTreeMap<MaterialId, PbrMaterial>,
    textures: BTreeMap<TextureId, Arc<TextureData>>,
    lights: BTreeMap<LightId, Light>,
    cameras: BTreeMap<CameraId, Camera>,
    active_camera: CameraId,
    environment: EnvironmentSettings,
    animation: AnimationState,
    gravity: [f32; 3],
    version: u64,
    max_known_id: u64,
}

impl CompactSceneSnapshot {
    pub(crate) fn capture(scene: &Scene, pool: &mut AssetPool) -> Self {
        let meshes = scene
            .meshes
            .iter()
            .map(|(&id, asset)| (id, (asset.name.clone(), pool.intern_mesh(&asset.mesh))))
            .collect();
        let textures = scene
            .textures
            .iter()
            .map(|(&id, tex)| (id, pool.intern_texture(tex)))
            .collect();
        Self {
            name: scene.name.clone(),
            entities: scene.entities.clone(),
            meshes,
            materials: scene.materials.clone(),
            textures,
            lights: scene.lights.clone(),
            cameras: scene.cameras.clone(),
            active_camera: scene.active_camera,
            environment: scene.environment.clone(),
            animation: scene.animation.clone(),
            gravity: scene.gravity,
            version: scene.version,
            max_known_id: max_scene_id(scene),
        }
    }

    pub(crate) fn restore(&self) -> Scene {
        let mut scene = Scene::new_empty(&self.name);
        scene.entities = self.entities.clone();
        scene.meshes = self
            .meshes
            .iter()
            .map(|(&id, (name, mesh_arc))| {
                (
                    id,
                    MeshAsset {
                        id,
                        name: name.clone(),
                        mesh: (**mesh_arc).clone(),
                    },
                )
            })
            .collect();
        scene.materials = self.materials.clone();
        scene.textures = self
            .textures
            .iter()
            .map(|(&id, tex_arc)| (id, (**tex_arc).clone()))
            .collect();
        scene.lights = self.lights.clone();
        scene.cameras = self.cameras.clone();
        scene.active_camera = self.active_camera;
        scene.environment = self.environment.clone();
        scene.animation = self.animation.clone();
        scene.gravity = self.gravity;
        scene.version = self.version;
        scene.reserve_id_above(self.max_known_id);
        scene
    }

    pub(crate) fn mesh_arcs(&self) -> impl Iterator<Item = &Arc<TriMesh>> {
        self.meshes.values().map(|(_, arc)| arc)
    }

    pub(crate) fn texture_arcs(&self) -> impl Iterator<Item = &Arc<TextureData>> {
        self.textures.values()
    }
}

/// Memory-efficiency telemetry for the deduplicated Undo/Redo and named-checkpoint asset pool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPoolStats {
    pub undo_entries: usize,
    pub redo_entries: usize,
    pub snapshot_count: usize,
    pub unique_meshes: usize,
    pub total_mesh_refs: usize,
    pub unique_textures: usize,
    pub total_texture_refs: usize,
    pub unique_mesh_bytes: usize,
    pub unshared_mesh_bytes_estimate: usize,
    pub unique_texture_bytes: usize,
    pub unshared_texture_bytes_estimate: usize,
}

#[inline]
fn trimesh_heap_bytes(mesh: &TriMesh) -> usize {
    mesh.vertices.len() * std::mem::size_of::<Vertex>()
        + mesh.indices.len() * std::mem::size_of::<u32>()
}

#[inline]
fn texture_heap_bytes(tex: &TextureData) -> usize {
    tex.pixels.len()
}

pub(crate) fn compute_pool_stats<'a>(
    undo_entries: usize,
    redo_entries: usize,
    snapshot_count: usize,
    snapshots: impl Iterator<Item = &'a CompactSceneSnapshot>,
) -> HistoryPoolStats {
    let mut seen_meshes: HashSet<usize> = HashSet::new();
    let mut seen_textures: HashSet<usize> = HashSet::new();
    let mut stats = HistoryPoolStats {
        undo_entries,
        redo_entries,
        snapshot_count,
        ..Default::default()
    };

    for snap in snapshots {
        for mesh_arc in snap.mesh_arcs() {
            let bytes = trimesh_heap_bytes(mesh_arc);
            stats.total_mesh_refs += 1;
            stats.unshared_mesh_bytes_estimate += bytes;
            let ptr = Arc::as_ptr(mesh_arc) as usize;
            if seen_meshes.insert(ptr) {
                stats.unique_meshes += 1;
                stats.unique_mesh_bytes += bytes;
            }
        }
        for tex_arc in snap.texture_arcs() {
            let bytes = texture_heap_bytes(tex_arc);
            stats.total_texture_refs += 1;
            stats.unshared_texture_bytes_estimate += bytes;
            let ptr = Arc::as_ptr(tex_arc) as usize;
            if seen_textures.insert(ptr) {
                stats.unique_textures += 1;
                stats.unique_texture_bytes += bytes;
            }
        }
    }

    stats
}

pub(crate) fn max_scene_id(scene: &Scene) -> u64 {
    let mut max_id = scene.active_camera.0;
    for id in scene.entities.keys() {
        max_id = max_id.max(id.0);
    }
    for id in scene.meshes.keys() {
        max_id = max_id.max(id.0);
    }
    for id in scene.materials.keys() {
        max_id = max_id.max(id.0);
    }
    for id in scene.textures.keys() {
        max_id = max_id.max(id.0);
    }
    for id in scene.lights.keys() {
        max_id = max_id.max(id.0);
    }
    for id in scene.cameras.keys() {
        max_id = max_id.max(id.0);
    }
    for track in &scene.animation.tracks {
        let tid = match track.target {
            TrackTarget::EntityTranslation { entity_id }
            | TrackTarget::EntityRotationEuler { entity_id }
            | TrackTarget::EntityScale { entity_id }
            | TrackTarget::BoneRotationEuler { entity_id, .. } => entity_id.0,
            TrackTarget::MaterialBaseColor { material_id }
            | TrackTarget::MaterialEmissiveStrength { material_id } => material_id.0,
            TrackTarget::LightIntensity { light_id } => light_id.0,
            TrackTarget::CameraPosition { camera_id }
            | TrackTarget::CameraTarget { camera_id } => camera_id.0,
        };
        max_id = max_id.max(tid);
    }
    max_id
}

// ============================================================================
// Compact Shared-Mesh `.barys` Persistence (100% Scene JSON + Gzip Compatible)
// ============================================================================

#[derive(Serialize)]
struct CompactScenePayload<'a> {
    name: &'a str,
    entities: Cow<'a, BTreeMap<EntityId, Entity>>,
    meshes: BTreeMap<MeshId, &'a MeshAsset>,
    materials: Cow<'a, BTreeMap<MaterialId, PbrMaterial>>,
    textures: BTreeMap<TextureId, &'a TextureData>,
    lights: &'a BTreeMap<LightId, Light>,
    cameras: &'a BTreeMap<CameraId, Camera>,
    active_camera: CameraId,
    environment: &'a EnvironmentSettings,
    animation: &'a AnimationState,
    gravity: [f32; 3],
    next_id: u64,
    version: u64,
}

/// Deduplicate identical `TriMesh` geometry & `TextureData` buffers, then stream JSON
/// directly into a `Compression::default()` gzip stream (v2 `.barys` format).
///
/// The decompressed JSON matches `bary_scene::Scene`'s exact serde schema, ensuring
/// 100% forward & backward compatibility with legacy plain-JSON and gzip `.barys` files.
pub(crate) fn serialize_compact_barys(scene: &Scene) -> Result<Vec<u8>, CommandError> {
    // 1. Deduplicate identical meshes (same bit-exact vertices & indices)
    let mut mesh_buckets: HashMap<(usize, usize, u64), Vec<MeshId>> =
        HashMap::with_capacity(scene.meshes.len());
    let mut mesh_remap: HashMap<MeshId, MeshId> = HashMap::new();
    let mut compact_meshes: BTreeMap<MeshId, &MeshAsset> = BTreeMap::new();

    for (&mid, asset) in &scene.meshes {
        let key = (
            asset.mesh.vertices.len(),
            asset.mesh.indices.len(),
            hash_trimesh_geometry(&asset.mesh),
        );
        let bucket = mesh_buckets.entry(key).or_default();
        if let Some(&canonical_id) = bucket
            .iter()
            .find(|&&cid| tri_mesh_geometry_eq(&scene.meshes[&cid].mesh, &asset.mesh))
        {
            mesh_remap.insert(mid, canonical_id);
        } else {
            bucket.push(mid);
            compact_meshes.insert(mid, asset);
        }
    }

    let entities = if mesh_remap.is_empty() {
        Cow::Borrowed(&scene.entities)
    } else {
        let mut remapped = scene.entities.clone();
        for ent in remapped.values_mut() {
            if let Some(mid) = ent.mesh_id
                && let Some(&canonical_id) = mesh_remap.get(&mid)
            {
                ent.mesh_id = Some(canonical_id);
            }
        }
        Cow::Owned(remapped)
    };

    // 2. Deduplicate identical textures (same dimensions, colorspace & raw RGBA pixels)
    let mut tex_buckets: HashMap<(u32, u32, bool, usize, u64), Vec<TextureId>> =
        HashMap::with_capacity(scene.textures.len());
    let mut tex_remap: HashMap<TextureId, TextureId> = HashMap::new();
    let mut compact_textures: BTreeMap<TextureId, &TextureData> = BTreeMap::new();

    for (&tid, tex) in &scene.textures {
        let key = (
            tex.width,
            tex.height,
            tex.srgb,
            tex.pixels.len(),
            hash_bytes(0xcbf2_9ce4_8422_2325, &tex.pixels),
        );
        let bucket = tex_buckets.entry(key).or_default();
        if let Some(&canonical_id) = bucket.iter().find(|&&cid| {
            let other = &scene.textures[&cid];
            other.width == tex.width
                && other.height == tex.height
                && other.srgb == tex.srgb
                && other.pixels == tex.pixels
        }) {
            tex_remap.insert(tid, canonical_id);
        } else {
            bucket.push(tid);
            compact_textures.insert(tid, tex);
        }
    }

    let materials = if tex_remap.is_empty() {
        Cow::Borrowed(&scene.materials)
    } else {
        let mut remapped = scene.materials.clone();
        let remap_slot = |slot: &mut Option<TextureId>| {
            if let Some(tid) = *slot
                && let Some(&canonical_id) = tex_remap.get(&tid)
            {
                *slot = Some(canonical_id);
            }
        };
        for mat in remapped.values_mut() {
            remap_slot(&mut mat.albedo_texture);
            remap_slot(&mut mat.normal_texture);
            remap_slot(&mut mat.metallic_roughness_texture);
            remap_slot(&mut mat.emissive_texture);
        }
        Cow::Owned(remapped)
    };

    let payload = CompactScenePayload {
        name: &scene.name,
        entities,
        meshes: compact_meshes,
        materials,
        textures: compact_textures,
        lights: &scene.lights,
        cameras: &scene.cameras,
        active_camera: scene.active_camera,
        environment: &scene.environment,
        animation: &scene.animation,
        gravity: scene.gravity,
        next_id: max_scene_id(scene).max(9).saturating_add(1),
        version: scene.version,
    };

    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    serde_json::to_writer(&mut encoder, &payload)?;
    let compressed = encoder.finish()?;
    Ok(compressed)
}

/// Load a `.barys` project payload, transparently decoding both gzip-compressed v2 `.barys`
/// and legacy uncompressed plain-JSON `.barys` files.
pub(crate) fn deserialize_barys(raw: &[u8]) -> Result<Scene, CommandError> {
    if raw.len() >= 2 && raw[0] == 0x1F && raw[1] == 0x8B {
        let mut decoder = GzDecoder::new(raw);
        let mut decoded = Vec::new();
        decoder.read_to_end(&mut decoded)?;
        Ok(serde_json::from_slice(&decoded)?)
    } else {
        Ok(serde_json::from_slice(raw)?)
    }
}
