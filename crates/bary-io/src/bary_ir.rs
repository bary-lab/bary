//! Canonical bi-directional `BarySceneIR v1` (`schema: "bary.scene.v1"`) interchange format.
//!
//! Designed for 100% lossless interoperability between the Rust `bary-studio` workbench
//! and the TypeScript/WebGPU `bary` runtime, with deterministic key and array ordering
//! so exported `.bary.json` files produce clean, minimal Git diffs.

use crate::IoError;
use base64::Engine as _;
use bary_geo::{BodyMotion, ColliderShape, PrimitiveSpec, RigidBodyState, TriMesh, Vertex};
use bary_math::{Quat, Transform, Vec2, Vec3};
#[cfg(feature = "full-io")]
use bary_scene::TextureData;
use bary_scene::{
    AlphaMode, Camera, CameraId, Entity, EntityId, EnvironmentSettings, InterpolationMode, Keyframe,
    Light, LightId, LightKind, LightUnit, MaterialId, PbrMaterial, Scene, SkyModel, TextureId,
    ToneMapper, TrackTarget,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Value};
use std::path::Path;

pub const BARY_SCENE_IR_SCHEMA: &str = "bary.scene.v1";
pub const BARY_SCENE_IR_VERSION: &str = "1.0.0";
pub const BARY_STUDIO_GENERATOR: &str = "bary-studio";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarySceneIR {
    pub schema: String,
    pub version: String,
    pub meta: BarySceneMeta,
    pub environment: BaryEnvironment,
    pub cameras: Vec<BaryCamera>,
    pub lights: Vec<BaryLight>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<BaryTexture>,
    pub materials: Vec<BaryMaterial>,
    pub nodes: Vec<BaryNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animations: Vec<BaryAnimationClip>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BaryAnimationPath {
    Translation,
    Rotation,
    Scale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BaryAnimationInterpolation {
    #[default]
    Linear,
    Step,
    Cubic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryAnimationChannel {
    pub node_id: String,
    pub path: BaryAnimationPath,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpolation: Option<BaryAnimationInterpolation>,
    pub times: Vec<f32>,
    pub values: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryAnimationClip {
    pub id: String,
    pub name: String,
    pub duration: f32,
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    pub looping: Option<bool>,
    pub channels: Vec<BaryAnimationChannel>,
}

/// Embedded RGBA8 PNG texture asset inside `BarySceneIR v1` (optional for backward compatibility).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryTexture {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub srgb: bool,
    pub data_uri: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BarySceneMeta {
    pub name: String,
    pub generator: String,
    pub up_axis: String,
    pub units: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryEnvironment {
    pub background: [f32; 3],
    pub ambient_intensity: f32,
    pub exposure: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hdri_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone_mapping: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fog_color: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fog_density: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fog_height_falloff: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fog_anisotropy: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom_intensity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom_threshold: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vignette: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chromatic_aberration: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub film_grain: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_rotation: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_elevation_deg: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_azimuth_deg: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryCamera {
    pub id: String,
    pub name: String,
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub fov_deg: f32,
    pub near: f32,
    pub far: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ortho_half_height: Option<f32>,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub shift_x: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub shift_y: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dof_focus_distance: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dof_f_stop: Option<f32>,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BaryLightKind {
    Directional,
    Point,
    Spot,
    RectArea,
    DiskArea,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryLight {
    pub id: String,
    pub name: String,
    pub kind: BaryLightKind,
    pub color: [f32; 3],
    pub intensity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub range: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner_cone_deg: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_cone_deg: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spread_deg: Option<f32>,
    pub cast_shadow: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BaryAlphaMode {
    Opaque,
    Mask,
    Blend,
}

impl From<AlphaMode> for BaryAlphaMode {
    fn from(value: AlphaMode) -> Self {
        match value {
            AlphaMode::Opaque => BaryAlphaMode::Opaque,
            AlphaMode::Mask => BaryAlphaMode::Mask,
            AlphaMode::Blend => BaryAlphaMode::Blend,
        }
    }
}

impl From<BaryAlphaMode> for AlphaMode {
    fn from(value: BaryAlphaMode) -> Self {
        match value {
            BaryAlphaMode::Opaque => AlphaMode::Opaque,
            BaryAlphaMode::Mask => AlphaMode::Mask,
            BaryAlphaMode::Blend => AlphaMode::Blend,
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryMaterial {
    pub id: String,
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub emissive_strength: f32,
    pub ior: f32,
    pub transmission: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub clearcoat: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clearcoat_roughness: Option<f32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub unlit: bool,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub sheen: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheen_color: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheen_roughness: Option<f32>,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub anisotropy: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub anisotropy_rotation: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specular_factor: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specular_color: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub iridescence: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iridescence_ior: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iridescence_thickness: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_factor: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attenuation_distance: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attenuation_color: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dispersion: Option<f32>,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub subsurface: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subsurface_color: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subsurface_radius: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_scale: Option<f32>,
    pub alpha_mode: BaryAlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub albedo_texture_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_texture_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metallic_roughness_texture_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emissive_texture_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anisotropy_texture_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BaryGeometryKind {
    Box,
    Sphere,
    Cylinder,
    Plane,
    Torus,
    GltfRef,
    MeshInline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryGeometry {
    pub kind: BaryGeometryKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<JsonMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryPhysics {
    pub body_type: String,
    pub mass: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaryNode {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub position: [f32; 3],
    pub rotation_quat: [f32; 4],
    pub scale: [f32; 3],
    pub visible: bool,
    pub grounded: bool,
    #[serde(default)]
    pub material_id: Option<String>,
    pub geometry: BaryGeometry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics: Option<BaryPhysics>,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl BarySceneIR {
    /// Normalize ordering across all collections for deterministic Git-friendly serialization.
    /// Sort every collection deterministically by its string ID using a compact in-place heapsort
    /// (avoids 5 separate ~2.5 KiB driftsort monomorphizations across camera/light/tex/mat/node types).
    pub fn sort_deterministically(&mut self) {
        fn sort_by_id<T>(arr: &mut [T], id: fn(&T) -> &str) {
            let n = arr.len();
            if n <= 1 {
                return;
            }
            let sift = |a: &mut [T], mut root: usize, end: usize| {
                loop {
                    let left = root * 2 + 1;
                    if left >= end {
                        break;
                    }
                    let mut best = root;
                    if id(&a[left]) > id(&a[best]) {
                        best = left;
                    }
                    let right = left + 1;
                    if right < end && id(&a[right]) > id(&a[best]) {
                        best = right;
                    }
                    if best == root {
                        break;
                    }
                    a.swap(root, best);
                    root = best;
                }
            };
            for start in (0..n / 2).rev() {
                sift(arr, start, n);
            }
            for end in (1..n).rev() {
                arr.swap(0, end);
                sift(arr, 0, end);
            }
        }
        sort_by_id(&mut self.cameras, |c| &c.id);
        sort_by_id(&mut self.lights, |l| &l.id);
        sort_by_id(&mut self.textures, |t| &t.id);
        sort_by_id(&mut self.materials, |m| &m.id);
        sort_by_id(&mut self.nodes, |n| &n.id);
        sort_by_id(&mut self.animations, |a| &a.id);
        for clip in &mut self.animations {
            crate::svg_blueprint::heapsort_by(&mut clip.channels, |a, b| {
                let rank = |p: BaryAnimationPath| match p {
                    BaryAnimationPath::Translation => 0u8,
                    BaryAnimationPath::Rotation => 1u8,
                    BaryAnimationPath::Scale => 2u8,
                };
                a.node_id.cmp(&b.node_id).then_with(|| rank(a.path).cmp(&rank(b.path))).is_gt()
            });
        }
    }

    /// Serialize to canonical pretty-printed JSON with deterministic field and collection ordering.
    pub fn to_canonical_json(&self) -> Result<String, IoError> {
        let mut copy = self.clone();
        copy.sort_deterministically();
        Ok(serde_json::to_string_pretty(&copy)?)
    }

    /// Serialize to compact single-line JSON with deterministic field and collection ordering.
    pub fn to_compact_json(&self) -> Result<String, IoError> {
        let mut copy = self.clone();
        copy.sort_deterministically();
        Ok(serde_json::to_string(&copy)?)
    }
}

#[inline]
fn clean_f32(v: f32) -> f32 {
    if !v.is_finite() || v == 0.0 { 0.0 } else { v }
}

#[inline]
fn clean_arr3(v: [f32; 3]) -> [f32; 3] {
    [clean_f32(v[0]), clean_f32(v[1]), clean_f32(v[2])]
}

#[inline]
fn clean_arr4(v: [f32; 4]) -> [f32; 4] {
    [
        clean_f32(v[0]),
        clean_f32(v[1]),
        clean_f32(v[2]),
        clean_f32(v[3]),
    ]
}

fn fmt_camera_id(id: CameraId) -> String {
    format!("cam_{}", id.0)
}

fn fmt_light_id(id: LightId) -> String {
    format!("light_{}", id.0)
}

fn fmt_material_id(id: MaterialId) -> String {
    format!("mat_{}", id.0)
}

fn fmt_texture_id(id: TextureId) -> String {
    format!("tex_{}", id.0)
}

fn fmt_node_id(id: EntityId) -> String {
    format!("node_{}", id.0)
}

fn parse_prefixed_id(raw: &str, prefix: &str) -> Option<u64> {
    raw.strip_prefix(prefix)?.parse::<u64>().ok()
}

fn sky_model_to_preset(env: &EnvironmentSettings) -> Option<String> {
    if let Some(ref path) = env.hdri_path
        && !path.is_empty()
    {
        return Some(path.clone());
    }
    let name = match env.sky_model {
        SkyModel::StudioGradient => "studio_gradient",
        SkyModel::NishitaPhysical => "nishita_physical",
        SkyModel::StudioSoftboxDome => "studio_softbox_dome",
        SkyModel::NightCityGlow => "night_city_glow",
        SkyModel::BlackStudio => "black_studio",
    };
    Some(name.to_string())
}

fn tone_mapper_to_ir(tm: ToneMapper) -> Option<String> {
    let name = match tm {
        ToneMapper::AgxPunchy => "agx-punchy",
        ToneMapper::AgxBase => "agx",
        ToneMapper::AcesFilmic => "aces",
        ToneMapper::Neutral => "neutral",
    };
    Some(name.to_string())
}

fn apply_tone_mapping(env: &mut EnvironmentSettings, tm: Option<&str>) {
    env.tone_mapper = match tm {
        Some("agx" | "agx_base") => ToneMapper::AgxBase,
        Some("aces" | "aces_filmic") => ToneMapper::AcesFilmic,
        Some("neutral") => ToneMapper::Neutral,
        _ => ToneMapper::AgxPunchy,
    };
}

fn apply_hdri_preset(env: &mut EnvironmentSettings, preset: Option<&str>) {
    match preset {
        Some("studio_gradient") | None => {
            env.sky_model = SkyModel::StudioGradient;
            env.hdri_path = None;
        }
        Some("nishita_physical") => {
            env.sky_model = SkyModel::NishitaPhysical;
            env.hdri_path = None;
        }
        Some("studio_softbox_dome") => {
            env.sky_model = SkyModel::StudioSoftboxDome;
            env.hdri_path = None;
        }
        Some("night_city_glow") => {
            env.sky_model = SkyModel::NightCityGlow;
            env.hdri_path = None;
        }
        Some("black_studio") => {
            env.sky_model = SkyModel::BlackStudio;
            env.hdri_path = None;
        }
        Some(other) => {
            env.hdri_path = Some(other.to_string());
        }
    }
}

fn mesh_has_vertex_colors(mesh: &TriMesh) -> bool {
    mesh.vertices.iter().any(|v| {
        (v.color[0] - 1.0).abs() > 1e-4
            || (v.color[1] - 1.0).abs() > 1e-4
            || (v.color[2] - 1.0).abs() > 1e-4
            || (v.color[3] - 1.0).abs() > 1e-4
    })
}

#[inline(never)]
fn f32_slice_val(vals: &[f32]) -> Value {
    Value::Array(vals.iter().map(|&v| Value::from(v)).collect())
}

#[inline(never)]
fn u32_slice_val(vals: &[u32]) -> Value {
    Value::Array(vals.iter().map(|&v| Value::from(v)).collect())
}

#[inline(never)]
fn put_f32(m: &mut JsonMap<String, Value>, k: &str, v: f32) {
    m.insert(k.to_owned(), Value::from(clean_f32(v)));
}

#[inline(never)]
fn put_u32(m: &mut JsonMap<String, Value>, k: &str, v: u32) {
    m.insert(k.to_owned(), Value::from(v));
}

fn build_inline_mesh_params(mesh: &TriMesh) -> JsonMap<String, Value> {
    let mut params = JsonMap::new();
    let positions: Vec<f32> = mesh
        .vertices
        .iter()
        .flat_map(|v| clean_arr3(v.position))
        .collect();
    let normals: Vec<f32> = mesh
        .vertices
        .iter()
        .flat_map(|v| clean_arr3(v.normal))
        .collect();
    let uvs: Vec<f32> = mesh
        .vertices
        .iter()
        .flat_map(|v| [clean_f32(v.uv[0]), clean_f32(v.uv[1])])
        .collect();
    if mesh_has_vertex_colors(mesh) {
        let colors: Vec<f32> = mesh
            .vertices
            .iter()
            .flat_map(|v| clean_arr4(v.color))
            .collect();
        params.insert("colors".into(), f32_slice_val(&colors));
    }
    params.insert("indices".into(), u32_slice_val(&mesh.indices));
    params.insert("normals".into(), f32_slice_val(&normals));
    params.insert("positions".into(), f32_slice_val(&positions));
    params.insert("uvs".into(), f32_slice_val(&uvs));
    params
}

fn export_node_geometry(scene: &Scene, ent: &Entity) -> BaryGeometry {
    let mesh_opt = ent.mesh_id.and_then(|mid| scene.meshes.get(&mid)).map(|a| &a.mesh);
    let (bounds_min, bounds_max) = if let Some(mesh) = mesh_opt {
        let aabb = mesh.compute_aabb();
        if aabb.is_valid() {
            (clean_arr3(aabb.min.to_array()), clean_arr3(aabb.max.to_array()))
        } else {
            ([0.0; 3], [0.0; 3])
        }
    } else {
        ([0.0; 3], [0.0; 3])
    };

    // Preserve parametric primitive representation when unmodified by topology or vertex-color edits
    if let Some(ref prim) = ent.primitive {
        let matches_mesh = match mesh_opt {
            Some(actual) => {
                let reference = prim.build();
                actual.vertex_count() == reference.vertex_count()
                    && actual.triangle_count() == reference.triangle_count()
                    && !mesh_has_vertex_colors(actual)
            }
            None => true,
        };
        if matches_mesh {
            let mut params = JsonMap::new();
            let kind = match *prim {
                PrimitiveSpec::Cube { size } => {
                    let s = clean_arr3(size);
                    put_f32(&mut params, "depth", s[2]);
                    put_f32(&mut params, "height", s[1]);
                    params.insert("size".into(), f32_slice_val(&s));
                    put_f32(&mut params, "width", s[0]);
                    Some(BaryGeometryKind::Box)
                }
                PrimitiveSpec::UvSphere {
                    radius,
                    segments,
                    rings,
                } => {
                    put_f32(&mut params, "radius", radius);
                    put_u32(&mut params, "rings", rings);
                    put_u32(&mut params, "segments", segments);
                    Some(BaryGeometryKind::Sphere)
                }
                PrimitiveSpec::IcoSphere {
                    radius,
                    subdivisions,
                } => {
                    params.insert("icosphere".into(), Value::Bool(true));
                    put_f32(&mut params, "radius", radius);
                    put_u32(&mut params, "subdivisions", subdivisions);
                    Some(BaryGeometryKind::Sphere)
                }
                PrimitiveSpec::Cylinder {
                    radius,
                    height,
                    segments,
                } => {
                    put_f32(&mut params, "height", height);
                    put_f32(&mut params, "radius", radius);
                    put_u32(&mut params, "segments", segments);
                    Some(BaryGeometryKind::Cylinder)
                }
                PrimitiveSpec::Plane {
                    width,
                    depth,
                    subdivisions_x,
                    subdivisions_z,
                } => {
                    put_f32(&mut params, "depth", depth);
                    put_u32(&mut params, "subdivisionsX", subdivisions_x);
                    put_u32(&mut params, "subdivisionsZ", subdivisions_z);
                    put_f32(&mut params, "width", width);
                    Some(BaryGeometryKind::Plane)
                }
                PrimitiveSpec::Torus {
                    major_radius,
                    minor_radius,
                    major_segments,
                    minor_segments,
                } => {
                    put_f32(&mut params, "majorRadius", major_radius);
                    put_u32(&mut params, "majorSegments", major_segments);
                    put_f32(&mut params, "minorRadius", minor_radius);
                    put_u32(&mut params, "minorSegments", minor_segments);
                    Some(BaryGeometryKind::Torus)
                }
                PrimitiveSpec::Cone { .. } | PrimitiveSpec::Capsule { .. } => None,
            };
            if let Some(kind) = kind {
                return BaryGeometry {
                    kind,
                    params: Some(params),
                    uri: None,
                    bounds_min,
                    bounds_max,
                };
            }
        }
    }

    if let Some(mesh) = mesh_opt {
        BaryGeometry {
            kind: BaryGeometryKind::MeshInline,
            params: Some(build_inline_mesh_params(mesh)),
            uri: None,
            bounds_min,
            bounds_max,
        }
    } else {
        BaryGeometry {
            kind: BaryGeometryKind::Box,
            params: None,
            uri: None,
            bounds_min,
            bounds_max,
        }
    }
}

/// Export a live `Scene` to the canonical `BarySceneIR v1` (`bary.scene.v1`) representation.
pub fn export_scene_to_bary_ir(scene: &Scene) -> BarySceneIR {
    let cameras: Vec<BaryCamera> = scene
        .cameras
        .values()
        .map(|c| {
            let focal_mm =
                12.0 / (c.fov_y_deg.clamp(5.0, 140.0).to_radians() * 0.5).tan().max(1e-4);
            let has_dof = c.dof_aperture.is_finite() && c.dof_aperture > 1e-5;
            let dof_f_stop = has_dof.then(|| {
                clean_f32(
                    Camera::aperture_radius_to_f_stop(c.dof_aperture, focal_mm).clamp(0.5, 64.0),
                )
            });
            let dof_focus_distance = if has_dof {
                Some(clean_f32(c.effective_focus_distance()))
            } else {
                (c.dof_focus_distance.is_finite() && c.dof_focus_distance > 1e-3)
                    .then(|| clean_f32(c.dof_focus_distance))
            };
            BaryCamera {
                id: fmt_camera_id(c.id),
                name: c.name.clone(),
                position: clean_arr3(c.position.to_array()),
                target: clean_arr3(c.target.to_array()),
                up: clean_arr3(c.up.to_array()),
                fov_deg: clean_f32(c.fov_y_deg),
                near: clean_f32(c.near),
                far: clean_f32(c.far),
                projection: c.is_orthographic().then(|| "orthographic".to_string()),
                ortho_half_height: c.is_orthographic().then(|| clean_f32(c.ortho_half_height)),
                shift_x: clean_f32(c.shift_x),
                shift_y: clean_f32(c.shift_y),
                dof_focus_distance,
                dof_f_stop,
                active: c.id == scene.active_camera,
            }
        })
        .collect();

    let lights: Vec<BaryLight> = scene
        .lights
        .values()
        .filter(|l| l.enabled)
        .map(|l| {
            let (kind, inner_cone_deg, outer_cone_deg, size, up, spread_deg) = match l.kind {
                LightKind::Directional => (BaryLightKind::Directional, None, None, None, None, None),
                LightKind::Point => (BaryLightKind::Point, None, None, None, None, None),
                LightKind::Spot => (
                    BaryLightKind::Spot,
                    Some(clean_f32(l.inner_cone_deg)),
                    Some(clean_f32(l.outer_cone_deg)),
                    None,
                    None,
                    None,
                ),
                LightKind::RectArea => (
                    BaryLightKind::RectArea,
                    None,
                    None,
                    Some([clean_f32(l.size[0].max(0.02)), clean_f32(l.size[1].max(0.02))]),
                    Some(clean_arr3(l.up.normalize_or(Vec3::Y).to_array())),
                    (l.spread_deg < 179.9).then(|| clean_f32(l.spread_deg.clamp(5.0, 180.0))),
                ),
                LightKind::DiskArea => {
                    let d = clean_f32(l.size[0].max(0.02));
                    (
                        BaryLightKind::DiskArea,
                        None,
                        None,
                        Some([d, d]),
                        None,
                        (l.spread_deg < 179.9).then(|| clean_f32(l.spread_deg.clamp(5.0, 180.0))),
                    )
                }
            };
            BaryLight {
                id: fmt_light_id(l.id),
                name: l.name.clone(),
                kind,
                color: clean_arr3(l.color),
                intensity: clean_f32(l.intensity),
                unit: (l.unit != LightUnit::Legacy).then(|| l.unit.as_str().to_string()),
                position: clean_arr3(l.position.to_array()),
                direction: clean_arr3(l.direction.normalize_or(Vec3::NEG_Y).to_array()),
                range: clean_f32(l.range),
                inner_cone_deg,
                outer_cone_deg,
                size,
                up,
                spread_deg,
                cast_shadow: l.cast_shadows,
            }
        })
        .collect();

    let textures: Vec<BaryTexture> = scene
        .textures
        .values()
        .filter_map(|t| {
            let png_bytes = crate::png_enc::encode_rgba8_png(t.width, t.height, &t.pixels).ok()?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
            Some(BaryTexture {
                id: fmt_texture_id(t.id),
                name: t.name.clone(),
                width: t.width,
                height: t.height,
                srgb: t.srgb,
                data_uri: format!("data:image/png;base64,{encoded}"),
            })
        })
        .collect();

    let materials: Vec<BaryMaterial> = scene
        .materials
        .values()
        .map(|m| {
            let clearcoat = clean_f32(m.clearcoat);
            let sheen = clean_f32(m.sheen);
            let sheen_color = if sheen > 0.0 {
                Some(clean_arr3([
                    (m.sheen_tint[0] * sheen).clamp(0.0, 1.0),
                    (m.sheen_tint[1] * sheen).clamp(0.0, 1.0),
                    (m.sheen_tint[2] * sheen).clamp(0.0, 1.0),
                ]))
            } else {
                None
            };
            let anisotropy = clean_f32(m.anisotropy);
            BaryMaterial {
                id: fmt_material_id(m.id),
                name: m.name.clone(),
                base_color: clean_arr4(m.base_color),
                metallic: clean_f32(m.metallic),
                roughness: clean_f32(m.roughness),
                emissive: clean_arr3(m.emissive),
                emissive_strength: clean_f32(m.emissive_strength),
                ior: clean_f32(m.ior),
                transmission: clean_f32(m.transmission),
                clearcoat,
                clearcoat_roughness: if clearcoat > 0.0 {
                    Some(clean_f32(m.clearcoat_roughness))
                } else {
                    None
                },
                unlit: m.unlit,
                sheen,
                sheen_color,
                sheen_roughness: if sheen > 0.0 {
                    Some(clean_f32(m.sheen_roughness.clamp(0.0, 1.0)))
                } else {
                    None
                },
                anisotropy,
                anisotropy_rotation: if anisotropy > 0.0 {
                    clean_f32(m.anisotropy_rotation)
                } else {
                    0.0
                },
                specular_factor: if (m.specular_factor - 1.0).abs() > 1e-4 {
                    Some(clean_f32(m.specular_factor.clamp(0.0, 1.0)))
                } else {
                    None
                },
                specular_color: if m.specular_color[0].min(m.specular_color[1]).min(m.specular_color[2]) < 0.995 {
                    Some(clean_arr3(m.specular_color))
                } else {
                    None
                },
                iridescence: clean_f32(m.iridescence),
                iridescence_ior: if m.iridescence > 1e-4 {
                    Some(clean_f32(m.iridescence_ior.clamp(1.0, 3.0)))
                } else {
                    None
                },
                iridescence_thickness: if m.iridescence > 1e-4 {
                    Some(clean_f32(m.iridescence_thickness_nm.clamp(0.0, 1200.0)))
                } else {
                    None
                },
                thickness_factor: if m.transmission > 1e-4
                    && m.absorption_color[0].min(m.absorption_color[1]).min(m.absorption_color[2]) < 0.995
                    && m.absorption_distance > 1e-4
                    && m.absorption_distance < 50.0
                {
                    Some(1.0)
                } else {
                    None
                },
                attenuation_distance: if m.transmission > 1e-4
                    && m.absorption_color[0].min(m.absorption_color[1]).min(m.absorption_color[2]) < 0.995
                    && m.absorption_distance > 1e-4
                    && m.absorption_distance < 50.0
                {
                    Some(clean_f32(m.absorption_distance.clamp(0.001, 1000.0)))
                } else {
                    None
                },
                attenuation_color: if m.transmission > 1e-4
                    && m.absorption_color[0].min(m.absorption_color[1]).min(m.absorption_color[2]) < 0.995
                    && m.absorption_distance > 1e-4
                    && m.absorption_distance < 50.0
                {
                    Some(clean_arr3(m.absorption_color))
                } else {
                    None
                },
                dispersion: if m.dispersion > 1e-5 {
                    let khr_disp = (40.0 * m.dispersion / (m.ior - 1.0).max(0.05)).clamp(0.0, 20.0);
                    Some(clean_f32(khr_disp))
                } else {
                    None
                },
                subsurface: clean_f32(m.subsurface.clamp(0.0, 1.0)),
                subsurface_color: if m.subsurface > 1e-4 {
                    Some(clean_arr3(m.subsurface_color))
                } else {
                    None
                },
                subsurface_radius: if m.subsurface > 1e-4 {
                    Some(clean_arr3(m.subsurface_radius))
                } else {
                    None
                },
                normal_scale: if (m.normal_scale - 1.0).abs() > 1e-4 {
                    Some(clean_f32(m.normal_scale.clamp(0.0, 10.0)))
                } else {
                    None
                },
                alpha_mode: m.alpha_mode.into(),
                alpha_cutoff: clean_f32(m.alpha_cutoff),
                double_sided: m.double_sided,
                albedo_texture_id: m.albedo_texture.map(fmt_texture_id),
                normal_texture_id: m.normal_texture.map(fmt_texture_id),
                metallic_roughness_texture_id: m.metallic_roughness_texture.map(fmt_texture_id),
                emissive_texture_id: m.emissive_texture.map(fmt_texture_id),
                anisotropy_texture_id: m.anisotropy_texture.map(fmt_texture_id),
            }
        })
        .collect();

    // Precompute world AABBs (sorted by EntityId from BTreeMap -> O(log N) lookup, zero HashMap bloat)
    let world_boxes: Vec<(EntityId, bary_math::Aabb)> = scene
        .entities
        .keys()
        .filter_map(|&id| scene.world_aabb(id).map(|b| (id, b)))
        .collect();

    let nodes: Vec<BaryNode> = scene
        .entities
        .values()
        .map(|ent| {
            let grounded = if ent
                .tags
                .iter()
                .any(|t| t == "floor" || t == "environment" || t == "grounded")
            {
                true
            } else if let Ok(idx) = world_boxes.binary_search_by_key(&ent.id, |&(id, _)| id) {
                let b = &world_boxes[idx].1;
                b.min.y.abs() <= 0.05
                    || world_boxes.iter().any(|&(oid, ob)| {
                        oid != ent.id
                            && (b.min.y - ob.max.y).abs() <= 0.06
                            && b.min.x < ob.max.x
                            && b.max.x > ob.min.x
                            && b.min.z < ob.max.z
                            && b.max.z > ob.min.z
                    })
            } else {
                false
            };

            let physics = ent.rigid_body.as_ref().map(|rb| BaryPhysics {
                body_type: match rb.motion {
                    BodyMotion::Static => "static".into(),
                    BodyMotion::Dynamic => "dynamic".into(),
                },
                mass: clean_f32(rb.mass),
            });

            let q = if ent.transform.rotation.is_finite()
                && ent.transform.rotation.length_squared() > 1e-12
            {
                ent.transform.rotation.normalize()
            } else {
                Quat::IDENTITY
            };

            BaryNode {
                id: fmt_node_id(ent.id),
                name: ent.name.clone(),
                parent_id: ent.parent.map(fmt_node_id),
                position: clean_arr3(ent.transform.translation.to_array()),
                rotation_quat: clean_arr4(q.to_array()),
                scale: clean_arr3(ent.transform.scale.to_array()),
                visible: ent.visible,
                grounded,
                material_id: ent.material_id.map(fmt_material_id),
                geometry: export_node_geometry(scene, ent),
                physics,
                tags: ent.tags.clone(),
            }
        })
        .collect();

    let mut anim_channels: Vec<BaryAnimationChannel> = Vec::new();
    let mut max_kf_time = 0.0f32;
    for track in &scene.animation.tracks {
        if track.keyframes.is_empty() {
            continue;
        }
        let (entity_id, path) = match track.target {
            TrackTarget::EntityTranslation { entity_id } => (entity_id, BaryAnimationPath::Translation),
            TrackTarget::EntityRotationEuler { entity_id } => (entity_id, BaryAnimationPath::Rotation),
            TrackTarget::EntityScale { entity_id } => (entity_id, BaryAnimationPath::Scale),
            _ => continue,
        };
        if !scene.entities.contains_key(&entity_id) {
            continue;
        }
        let mut sorted_kfs: Vec<&Keyframe> = track
            .keyframes
            .iter()
            .filter(|k| k.time.is_finite() && k.time >= 0.0)
            .collect();
        if sorted_kfs.is_empty() {
            continue;
        }
        crate::svg_blueprint::heapsort_by(&mut sorted_kfs, |a, b| a.time.total_cmp(&b.time).is_gt());
        let interp = match sorted_kfs[0].interpolation {
            InterpolationMode::Step => BaryAnimationInterpolation::Step,
            InterpolationMode::Linear => BaryAnimationInterpolation::Linear,
            InterpolationMode::CubicBezier => BaryAnimationInterpolation::Cubic,
        };
        let mut times = Vec::with_capacity(sorted_kfs.len());
        let stride = if path == BaryAnimationPath::Rotation { 4 } else { 3 };
        let mut values = Vec::with_capacity(sorted_kfs.len() * stride);
        let mut prev_q: Option<Quat> = None;
        for kf in sorted_kfs {
            let t = clean_f32(kf.time.max(0.0));
            max_kf_time = max_kf_time.max(t);
            times.push(t);
            match path {
                BaryAnimationPath::Translation | BaryAnimationPath::Scale => {
                    values.push(clean_f32(kf.value[0]));
                    values.push(clean_f32(kf.value[1]));
                    values.push(clean_f32(kf.value[2]));
                }
                BaryAnimationPath::Rotation => {
                    let mut q = Transform::from_euler_deg(
                        Vec3::ZERO,
                        Vec3::new(clean_f32(kf.value[0]), clean_f32(kf.value[1]), clean_f32(kf.value[2])),
                        Vec3::ONE,
                    )
                    .rotation
                    .normalize();
                    if let Some(pq) = prev_q
                        && pq.dot(q) < 0.0
                    {
                        q = -q;
                    }
                    prev_q = Some(q);
                    values.push(clean_f32(q.x));
                    values.push(clean_f32(q.y));
                    values.push(clean_f32(q.z));
                    values.push(clean_f32(q.w));
                }
            }
        }
        anim_channels.push(BaryAnimationChannel {
            node_id: fmt_node_id(entity_id),
            path,
            interpolation: Some(interp),
            times,
            values,
        });
    }
    let animations = if anim_channels.is_empty() {
        Vec::new()
    } else {
        vec![BaryAnimationClip {
            id: "anim_main".to_string(),
            name: "MainTimeline".to_string(),
            duration: clean_f32(scene.animation.duration.max(max_kf_time).max(0.0)),
            looping: Some(scene.animation.looping),
            channels: anim_channels,
        }]
    };

    let mut ir = BarySceneIR {
        schema: BARY_SCENE_IR_SCHEMA.to_string(),
        version: BARY_SCENE_IR_VERSION.to_string(),
        meta: BarySceneMeta {
            name: scene.name.clone(),
            generator: BARY_STUDIO_GENERATOR.to_string(),
            up_axis: "Y".to_string(),
            units: "meters".to_string(),
            created_at: None,
        },
        environment: BaryEnvironment {
            background: clean_arr3(scene.environment.sky_horizon),
            ambient_intensity: clean_f32(scene.environment.ambient_intensity),
            exposure: clean_f32(scene.environment.exposure),
            hdri_preset: sky_model_to_preset(&scene.environment),
            tone_mapping: tone_mapper_to_ir(scene.environment.tone_mapper),
            fog_color: (scene.environment.fog_density > 1e-6)
                .then(|| clean_arr3(scene.environment.fog_albedo)),
            fog_density: (scene.environment.fog_density > 1e-6)
                .then(|| clean_f32(scene.environment.fog_density)),
            fog_height_falloff: (scene.environment.fog_density > 1e-6
                && scene.environment.fog_height_falloff > 1e-6)
                .then(|| clean_f32(scene.environment.fog_height_falloff)),
            fog_anisotropy: (scene.environment.fog_density > 1e-6
                && scene.environment.fog_anisotropy.abs() > 1e-4)
                .then(|| clean_f32(scene.environment.fog_anisotropy)),
            bloom_intensity: Some(clean_f32(scene.environment.bloom_intensity.max(0.0))),
            bloom_threshold: Some(clean_f32(scene.environment.bloom_threshold.max(0.0))),
            vignette: Some(clean_f32(scene.environment.vignette.clamp(0.0, 1.0))),
            chromatic_aberration: (scene.environment.chromatic_aberration > 1e-6)
                .then(|| clean_f32(scene.environment.chromatic_aberration.clamp(0.0, 0.05))),
            film_grain: (scene.environment.film_grain > 1e-6)
                .then(|| clean_f32(scene.environment.film_grain.clamp(0.0, 1.0))),
            background_rotation: (scene.environment.background_rotation.abs() > 1e-6)
                .then(|| clean_f32(scene.environment.background_rotation)),
            sun_elevation_deg: (scene.environment.sky_model == SkyModel::NishitaPhysical
                || (scene.environment.sun_elevation_deg - 32.0).abs() > 1e-3
                || (scene.environment.sun_azimuth_deg - 38.0).abs() > 1e-3)
                .then(|| clean_f32(scene.environment.sun_elevation_deg.clamp(-15.0, 90.0))),
            sun_azimuth_deg: (scene.environment.sky_model == SkyModel::NishitaPhysical
                || (scene.environment.sun_elevation_deg - 32.0).abs() > 1e-3
                || (scene.environment.sun_azimuth_deg - 38.0).abs() > 1e-3)
                .then(|| clean_f32(scene.environment.sun_azimuth_deg.clamp(-360.0, 360.0))),
        },
        cameras,
        lights,
        textures,
        materials,
        nodes,
        animations,
    };
    ir.sort_deterministically();
    ir
}

fn param_f32(params: Option<&JsonMap<String, Value>>, key: &str, default: f32) -> f32 {
    params
        .and_then(|m| m.get(key))
        .and_then(|v| v.as_f64())
        .map(|x| x as f32)
        .filter(|x| x.is_finite())
        .unwrap_or(default)
}

fn param_u32(params: Option<&JsonMap<String, Value>>, key: &str, default: u32) -> u32 {
    params
        .and_then(|m| m.get(key))
        .and_then(|v| v.as_u64())
        .map(|x| x as u32)
        .unwrap_or(default)
}

fn param_vec3(params: Option<&JsonMap<String, Value>>, key: &str) -> Option<[f32; 3]> {
    let arr = params?.get(key)?.as_array()?;
    if arr.len() < 3 {
        return None;
    }
    let x = arr[0].as_f64()? as f32;
    let y = arr[1].as_f64()? as f32;
    let z = arr[2].as_f64()? as f32;
    if x.is_finite() && y.is_finite() && z.is_finite() {
        Some([x, y, z])
    } else {
        None
    }
}

fn reconstruct_geometry(geom: &BaryGeometry) -> Result<(Option<PrimitiveSpec>, Option<TriMesh>), IoError> {
    let p = geom.params.as_ref();
    let bounds_size = [
        (geom.bounds_max[0] - geom.bounds_min[0]).abs().max(0.01),
        (geom.bounds_max[1] - geom.bounds_min[1]).abs().max(0.01),
        (geom.bounds_max[2] - geom.bounds_min[2]).abs().max(0.01),
    ];

    match geom.kind {
        BaryGeometryKind::Box => {
            if p.is_none()
                && geom.bounds_min == [0.0; 3]
                && geom.bounds_max == [0.0; 3]
            {
                return Ok((None, None));
            }
            let size = param_vec3(p, "size").unwrap_or_else(|| {
                [
                    param_f32(p, "width", bounds_size[0]),
                    param_f32(p, "height", bounds_size[1]),
                    param_f32(p, "depth", bounds_size[2]),
                ]
            });
            let spec = PrimitiveSpec::Cube { size };
            let mesh = spec.build();
            Ok((Some(spec), Some(mesh)))
        }
        BaryGeometryKind::Sphere => {
            let default_r = (bounds_size[0] * 0.5).max(0.05);
            let radius = param_f32(p, "radius", default_r);
            let is_ico = p
                .and_then(|m| m.get("icosphere"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let spec = if is_ico {
                PrimitiveSpec::IcoSphere {
                    radius,
                    subdivisions: param_u32(p, "subdivisions", 2),
                }
            } else {
                PrimitiveSpec::UvSphere {
                    radius,
                    segments: param_u32(p, "segments", 32),
                    rings: param_u32(p, "rings", 16),
                }
            };
            let mesh = spec.build();
            Ok((Some(spec), Some(mesh)))
        }
        BaryGeometryKind::Cylinder => {
            let radius = param_f32(p, "radius", (bounds_size[0] * 0.5).max(0.05));
            let height = param_f32(p, "height", bounds_size[1]);
            let segments = param_u32(p, "segments", 32);
            let spec = PrimitiveSpec::Cylinder {
                radius,
                height,
                segments,
            };
            let mesh = spec.build();
            Ok((Some(spec), Some(mesh)))
        }
        BaryGeometryKind::Plane => {
            let width = param_f32(p, "width", bounds_size[0]);
            let depth = param_f32(p, "depth", bounds_size[2]);
            let subdivisions_x = param_u32(p, "subdivisionsX", 1);
            let subdivisions_z = param_u32(p, "subdivisionsZ", 1);
            let spec = PrimitiveSpec::Plane {
                width,
                depth,
                subdivisions_x,
                subdivisions_z,
            };
            let mesh = spec.build();
            Ok((Some(spec), Some(mesh)))
        }
        BaryGeometryKind::Torus => {
            let major_radius = param_f32(p, "majorRadius", 0.6);
            let minor_radius = param_f32(p, "minorRadius", 0.2);
            let major_segments = param_u32(p, "majorSegments", 48);
            let minor_segments = param_u32(p, "minorSegments", 24);
            let spec = PrimitiveSpec::Torus {
                major_radius,
                minor_radius,
                major_segments,
                minor_segments,
            };
            let mesh = spec.build();
            Ok((Some(spec), Some(mesh)))
        }
        BaryGeometryKind::MeshInline => {
            let map = p.ok_or_else(|| {
                IoError::InvalidSceneIr("meshInline geometry missing 'params'".into())
            })?;
            let positions: Vec<f32> = map
                .get("positions")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    IoError::InvalidSceneIr("meshInline missing 'positions' array".into())
                })?
                .iter()
                .map(|x| x.as_f64().unwrap_or(0.0) as f32)
                .collect();
            let normals: Vec<f32> = map
                .get("normals")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                .unwrap_or_default();
            let uvs: Vec<f32> = map
                .get("uvs")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                .unwrap_or_default();
            let colors: Vec<f32> = map
                .get("colors")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().map(|x| x.as_f64().unwrap_or(1.0) as f32).collect())
                .unwrap_or_default();
            let indices: Vec<u32> = map
                .get("indices")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_u64().map(|u| u as u32)).collect())
                .unwrap_or_else(|| (0..(positions.len() / 3) as u32).collect());

            let vcount = positions.len() / 3;
            let color_stride = if colors.len() >= vcount * 4 {
                4
            } else if colors.len() >= vcount * 3 {
                3
            } else {
                0
            };
            let mut vertices = Vec::with_capacity(vcount);
            let has_normals = normals.len() >= vcount * 3;
            for i in 0..vcount {
                let px = clean_f32(positions[i * 3]);
                let py = clean_f32(positions[i * 3 + 1]);
                let pz = clean_f32(positions[i * 3 + 2]);
                let pos = Vec3::new(px, py, pz);
                let norm = if has_normals {
                    Vec3::new(
                        clean_f32(normals[i * 3]),
                        clean_f32(normals[i * 3 + 1]),
                        clean_f32(normals[i * 3 + 2]),
                    )
                } else {
                    Vec3::Y
                };
                let uv = if uvs.len() >= (i + 1) * 2 {
                    Vec2::new(clean_f32(uvs[i * 2]), clean_f32(uvs[i * 2 + 1]))
                } else {
                    Vec2::ZERO
                };
                let mut vert = Vertex::new(pos, norm, uv);
                if color_stride > 0 {
                    let co = i * color_stride;
                    vert.color = [
                        clean_f32(colors[co]).clamp(0.0, 1.0),
                        clean_f32(colors[co + 1]).clamp(0.0, 1.0),
                        clean_f32(colors[co + 2]).clamp(0.0, 1.0),
                        if color_stride == 4 {
                            clean_f32(colors[co + 3]).clamp(0.0, 1.0)
                        } else {
                            1.0
                        },
                    ];
                }
                vertices.push(vert);
            }
            let vc_u32 = vcount as u32;
            let safe_indices: Vec<u32> = indices
                .chunks_exact(3)
                .filter(|t| {
                    t[0] < vc_u32
                        && t[1] < vc_u32
                        && t[2] < vc_u32
                        && t[0] != t[1]
                        && t[1] != t[2]
                        && t[2] != t[0]
                })
                .flatten()
                .copied()
                .collect();
            let mut mesh = TriMesh::from_parts(vertices, safe_indices);
            if !has_normals && mesh.triangle_count() > 0 {
                mesh.recompute_normals();
            }
            Ok((None, Some(mesh)))
        }
        BaryGeometryKind::GltfRef => {
            if let Some(ref uri) = geom.uri {
                let p = Path::new(uri);
                if p.exists() {
                    let mut tmp = Scene::new_empty("GltfRefTmp");
                    if let Ok(ids) = crate::gltf_io::import_gltf(&mut tmp, p) {
                        let transformed_meshes: Vec<TriMesh> = ids
                            .iter()
                            .filter_map(|&id| {
                                let mid = tmp.entities.get(&id)?.mesh_id?;
                                let asset = tmp.meshes.get(&mid)?;
                                Some(asset.mesh.transformed(tmp.world_matrix(id)))
                            })
                            .collect();
                        if !transformed_meshes.is_empty() {
                            let refs: Vec<&TriMesh> = transformed_meshes.iter().collect();
                            return Ok((None, Some(TriMesh::merge_all(refs))));
                        }
                    }
                }
            }
            // Fallback bounding-box proxy if external URI is remote or unavailable offline
            let spec = PrimitiveSpec::Cube { size: bounds_size };
            Ok((None, Some(spec.build())))
        }
    }
}

#[inline(never)]
fn check_env_range(
    val: Option<f32>,
    lo: f32,
    hi: f32,
    field: &str,
) -> Result<Option<f32>, IoError> {
    match val {
        Some(v) if v.is_finite() && (lo..=hi).contains(&v) => Ok(Some(v)),
        Some(_) => Err(IoError::InvalidSceneIr(format!(
            "environment.{field} out of range [{lo}, {hi}]"
        ))),
        None => Ok(None),
    }
}

#[inline(never)]
fn resolve_opt_tex(
    tex_map: &[(&str, TextureId)],
    mat_id: &str,
    slot: &Option<String>,
    field: &str,
) -> Result<Option<TextureId>, IoError> {
    match slot {
        Some(s) => tex_map
            .binary_search_by_key(&s.as_str(), |&(k, _)| k)
            .map(|idx| Some(tex_map[idx].1))
            .map_err(|_| {
                IoError::InvalidSceneIr(format!(
                    "material '{mat_id}' references unknown {field} '{s}'"
                ))
            }),
        None => Ok(None),
    }
}

/// Import a `BarySceneIR v1` structure into a full native `Scene`, validating schema,
/// finite transforms, and acyclic parent hierarchy.
pub fn import_bary_ir_to_scene(ir: &BarySceneIR) -> Result<Scene, IoError> {
    if ir.schema != BARY_SCENE_IR_SCHEMA {
        return Err(IoError::InvalidSceneIr(format!(
            "unsupported schema '{}', expected '{}'",
            ir.schema, BARY_SCENE_IR_SCHEMA
        )));
    }

    let mut scene = Scene::new_empty(&ir.meta.name);
    if !ir.cameras.is_empty() {
        scene.cameras.clear();
    }
    if !ir.materials.is_empty() {
        scene.materials.clear();
    }

    // 1. Environment
    if !Vec3::from_array(ir.environment.background).is_finite()
        || !ir.environment.ambient_intensity.is_finite()
        || !ir.environment.exposure.is_finite()
    {
        return Err(IoError::InvalidSceneIr(
            "environment contains non-finite values".into(),
        ));
    }
    scene.environment.sky_horizon = ir.environment.background;
    scene.environment.ambient_intensity = ir.environment.ambient_intensity.max(0.0);
    scene.environment.exposure = ir.environment.exposure.clamp(0.05, 10.0);
    apply_hdri_preset(&mut scene.environment, ir.environment.hdri_preset.as_deref());
    apply_tone_mapping(&mut scene.environment, ir.environment.tone_mapping.as_deref());
    if let Some(fc) = ir.environment.fog_color {
        if !Vec3::from_array(fc).is_finite() {
            return Err(IoError::InvalidSceneIr(
                "environment.fogColor contains non-finite values".into(),
            ));
        }
        scene.environment.fog_albedo = [
            fc[0].clamp(0.0, 1.0),
            fc[1].clamp(0.0, 1.0),
            fc[2].clamp(0.0, 1.0),
        ];
    }
    if let Some(fd) = check_env_range(ir.environment.fog_density, 0.0, f32::MAX, "fogDensity")? {
        scene.environment.fog_density = fd.clamp(0.0, 10.0);
    }
    if let Some(fh) =
        check_env_range(ir.environment.fog_height_falloff, 0.0, f32::MAX, "fogHeightFalloff")?
    {
        scene.environment.fog_height_falloff = fh.clamp(0.0, 20.0);
    }
    if let Some(fa) = check_env_range(ir.environment.fog_anisotropy, -0.95, 0.95, "fogAnisotropy")? {
        scene.environment.fog_anisotropy = fa.clamp(-0.9, 0.9);
    }
    if let Some(bi) =
        check_env_range(ir.environment.bloom_intensity, 0.0, f32::MAX, "bloomIntensity")?
    {
        scene.environment.bloom_intensity = bi.clamp(0.0, 5.0);
    }
    if let Some(bt) =
        check_env_range(ir.environment.bloom_threshold, 0.0, f32::MAX, "bloomThreshold")?
    {
        scene.environment.bloom_threshold = bt.clamp(0.0, 100.0);
    }
    if let Some(vig) = check_env_range(ir.environment.vignette, 0.0, 1.0, "vignette")? {
        scene.environment.vignette = vig;
    }
    if let Some(ca) =
        check_env_range(ir.environment.chromatic_aberration, 0.0, 0.05, "chromaticAberration")?
    {
        scene.environment.chromatic_aberration = ca;
    }
    if let Some(fg) = check_env_range(ir.environment.film_grain, 0.0, 1.0, "filmGrain")? {
        scene.environment.film_grain = fg;
    }
    if let Some(rot) = check_env_range(
        ir.environment.background_rotation,
        f32::NEG_INFINITY,
        f32::INFINITY,
        "backgroundRotation",
    )? {
        scene.environment.background_rotation = rot;
    }
    let sun_el = check_env_range(ir.environment.sun_elevation_deg, -15.0, 90.0, "sunElevationDeg")?;
    let sun_az = check_env_range(ir.environment.sun_azimuth_deg, -360.0, 360.0, "sunAzimuthDeg")?;
    if sun_el.is_some() || sun_az.is_some() {
        if let Some(el) = sun_el {
            scene.environment.sun_elevation_deg = el;
        }
        if let Some(az) = sun_az {
            scene.environment.sun_azimuth_deg = az;
        }
        let el = scene.environment.sun_elevation_deg.to_radians();
        let az = scene.environment.sun_azimuth_deg.to_radians();
        scene.environment.sun_direction =
            Vec3::new(el.cos() * az.cos(), -el.sin(), -el.cos() * az.sin())
                .normalize_or(Vec3::NEG_Y);
    }

    // 2. Cameras
    let mut active_cam: Option<CameraId> = None;
    for c in &ir.cameras {
        let cid = match parse_prefixed_id(&c.id, "cam_") {
            Some(n) if n > 0 && !scene.cameras.contains_key(&CameraId(n)) => {
                scene.reserve_id_above(n);
                CameraId(n)
            }
            _ => scene.alloc_camera_id(),
        };
        let pos = Vec3::from_array(c.position);
        let target = Vec3::from_array(c.target);
        let up = Vec3::from_array(c.up);
        if !pos.is_finite() || !target.is_finite() || !up.is_finite() {
            return Err(IoError::InvalidSceneIr(format!(
                "camera '{}' has non-finite vectors",
                c.id
            )));
        }
        let fov_clamped = c.fov_deg.clamp(5.0, 140.0);
        let dof_focus_distance =
            check_env_range(c.dof_focus_distance, 1e-6, f32::MAX, "dofFocusDistance")?
                .unwrap_or(0.0);
        let dof_aperture = match check_env_range(c.dof_f_stop, 0.5, 64.0, "dofFStop")? {
            Some(f_stop) => {
                let focal_mm = 12.0 / (fov_clamped.to_radians() * 0.5).tan().max(1e-4);
                Camera::f_stop_to_aperture_radius(f_stop, focal_mm)
            }
            None => 0.0,
        };
        scene.cameras.insert(
            cid,
            Camera {
                id: cid,
                name: c.name.clone(),
                position: pos,
                target,
                up: up.normalize_or(Vec3::Y),
                fov_y_deg: fov_clamped,
                near: c.near.max(1e-4),
                far: c.far.max(c.near + 1.0),
                shift_x: c.shift_x.clamp(-2.0, 2.0),
                shift_y: c.shift_y.clamp(-2.0, 2.0),
                ortho_half_height: if c.projection.as_deref() == Some("orthographic") {
                    c.ortho_half_height
                        .filter(|v| v.is_finite() && *v > 1e-4)
                        .unwrap_or(5.0)
                } else {
                    0.0
                },
                dof_focus_distance,
                dof_aperture,
            },
        );
        if c.active || active_cam.is_none() {
            active_cam = Some(cid);
        }
    }
    if let Some(cid) = active_cam {
        scene.active_camera = cid;
    }

    // 3. Lights
    for l in &ir.lights {
        let lid = match parse_prefixed_id(&l.id, "light_") {
            Some(n) if n > 0 && !scene.lights.contains_key(&LightId(n)) => {
                scene.reserve_id_above(n);
                LightId(n)
            }
            _ => scene.alloc_light_id(),
        };
        let pos = Vec3::from_array(l.position);
        let dir = Vec3::from_array(l.direction);
        if !pos.is_finite() || !dir.is_finite() || !l.intensity.is_finite() {
            return Err(IoError::InvalidSceneIr(format!(
                "light '{}' has non-finite parameters",
                l.id
            )));
        }
        let kind = match l.kind {
            BaryLightKind::Directional => LightKind::Directional,
            BaryLightKind::Point => LightKind::Point,
            BaryLightKind::Spot => LightKind::Spot,
            BaryLightKind::RectArea => LightKind::RectArea,
            BaryLightKind::DiskArea => LightKind::DiskArea,
        };
        let size = l
            .size
            .filter(|s| s[0].is_finite() && s[1].is_finite() && s[0] > 0.0 && s[1] > 0.0)
            .map(|s| [s[0].max(0.02), s[1].max(0.02)])
            .unwrap_or([1.0, 1.0]);
        let up = l
            .up
            .map(Vec3::from_array)
            .filter(|v| v.is_finite())
            .map(|v| v.normalize_or(Vec3::Y))
            .unwrap_or(Vec3::Y);
        let spread_deg = l
            .spread_deg
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(5.0, 180.0))
            .unwrap_or(180.0);
        let unit = match l.unit.as_deref() {
            None => LightUnit::Legacy,
            Some(s) => LightUnit::from_str_opt(s).ok_or_else(|| {
                IoError::InvalidSceneIr(format!("light '{}' invalid unit '{s}'", l.id))
            })?,
        };
        scene.lights.insert(
            lid,
            Light {
                id: lid,
                name: l.name.clone(),
                kind,
                position: pos,
                direction: dir.normalize_or(Vec3::NEG_Y),
                color: l.color,
                intensity: l.intensity.max(0.0),
                unit,
                range: l.range.max(0.1),
                inner_cone_deg: l.inner_cone_deg.unwrap_or(25.0),
                outer_cone_deg: l.outer_cone_deg.unwrap_or(42.0),
                cast_shadows: l.cast_shadow,
                enabled: true,
                size,
                up,
                spread_deg,
                visible_to_camera: false,
            },
        );
    }

    // 3b. Embedded Textures (optional for backward compatibility; sorted Vec -> zero HashMap bloat)
    #[allow(unused_mut)]
    let mut tex_map: Vec<(&str, TextureId)> = Vec::new();
    for t in &ir.textures {
        let tid = match parse_prefixed_id(&t.id, "tex_") {
            Some(n) if n > 0 && !scene.textures.contains_key(&TextureId(n)) => {
                scene.reserve_id_above(n);
                TextureId(n)
            }
            _ => scene.alloc_texture_id(),
        };
        #[inline(never)]
        fn ir_tex_err(id: &str, msg: &str) -> IoError {
            IoError::InvalidSceneIr(format!("texture '{id}' {msg}"))
        }
        let b64 = t
            .data_uri
            .split_once(',')
            .map(|(_, payload)| payload)
            .ok_or_else(|| ir_tex_err(&t.id, "has invalid dataUri"))?;
        #[cfg(feature = "full-io")]
        {
            let raw_bytes = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .map_err(|_| ir_tex_err(&t.id, "base64 decode failed"))?;
            let dyn_img = image::load_from_memory(&raw_bytes)
                .map_err(|_| ir_tex_err(&t.id, "image decode failed"))?;
            let rgba = dyn_img.to_rgba8();
            let (w, h) = rgba.dimensions();
            if w == 0 || h == 0 || w > 16384 || h > 16384 {
                return Err(ir_tex_err(&t.id, "has invalid dimensions"));
            }
            scene.textures.insert(
                tid,
                TextureData {
                    id: tid,
                    name: t.name.clone(),
                    width: w,
                    height: h,
                    srgb: t.srgb,
                    pixels: rgba.into_raw(),
                    generation: 1,
                },
            );
            tex_map.push((t.id.as_str(), tid));
        }
        #[cfg(not(feature = "full-io"))]
        {
            let _ = (tid, b64);
            return Err(IoError::InvalidSceneIr(
                "decoding embedded PNG textures in BarySceneIR requires `bary` or `bary-pro` (`full-io` feature)"
                    .into(),
            ));
        }
    }
    crate::svg_blueprint::heapsort_by(&mut tex_map, |a, b| a.0 > b.0);

    // 4. Materials
    let mut mat_map: Vec<(&str, MaterialId)> = Vec::with_capacity(ir.materials.len());
    for m in &ir.materials {
        let mid = match parse_prefixed_id(&m.id, "mat_") {
            Some(n) if n > 0 && !scene.materials.contains_key(&MaterialId(n)) => {
                scene.reserve_id_above(n);
                MaterialId(n)
            }
            _ => scene.alloc_material_id(),
        };
        let (sheen, sheen_tint) = if let Some(sc) = m.sheen_color {
            let peak = sc[0].max(sc[1]).max(sc[2]).clamp(0.0, 1.0);
            if m.sheen > 1e-4 {
                let s = m.sheen.clamp(0.0, 1.0);
                let tint = if peak > 1e-4 {
                    [(sc[0] / s).clamp(0.0, 1.0), (sc[1] / s).clamp(0.0, 1.0), (sc[2] / s).clamp(0.0, 1.0)]
                } else {
                    [1.0, 1.0, 1.0]
                };
                (s, tint)
            } else if peak > 1e-4 {
                // External Khronos/bary-web IR carrying `sheenColor` without scalar `sheen`
                (peak, [(sc[0] / peak).clamp(0.0, 1.0), (sc[1] / peak).clamp(0.0, 1.0), (sc[2] / peak).clamp(0.0, 1.0)])
            } else {
                (0.0, [1.0, 1.0, 1.0])
            }
        } else {
            (m.sheen.clamp(0.0, 1.0), [1.0, 1.0, 1.0])
        };
        let mut pbr = PbrMaterial {
            id: mid,
            name: m.name.clone(),
            base_color: m.base_color,
            metallic: m.metallic.clamp(0.0, 1.0),
            roughness: m.roughness.clamp(0.0, 1.0),
            emissive: m.emissive,
            emissive_strength: m.emissive_strength.max(0.0),
            ior: m.ior.clamp(1.0, 4.0),
            transmission: m.transmission.clamp(0.0, 1.0),
            clearcoat: m.clearcoat.clamp(0.0, 1.0),
            unlit: m.unlit,
            sheen,
            sheen_tint,
            anisotropy: m.anisotropy.clamp(0.0, 1.0),
            anisotropy_rotation: m.anisotropy_rotation,
            alpha_mode: m.alpha_mode.into(),
            alpha_cutoff: m.alpha_cutoff.clamp(0.0, 1.0),
            double_sided: m.double_sided,
            albedo_texture: resolve_opt_tex(&tex_map, &m.id, &m.albedo_texture_id, "albedoTextureId")?,
            normal_texture: resolve_opt_tex(&tex_map, &m.id, &m.normal_texture_id, "normalTextureId")?,
            metallic_roughness_texture: resolve_opt_tex(
                &tex_map,
                &m.id,
                &m.metallic_roughness_texture_id,
                "metallicRoughnessTextureId",
            )?,
            emissive_texture: resolve_opt_tex(&tex_map, &m.id, &m.emissive_texture_id, "emissiveTextureId")?,
            anisotropy_texture: resolve_opt_tex(&tex_map, &m.id, &m.anisotropy_texture_id, "anisotropyTextureId")?,
            ..PbrMaterial::default_clay(mid, &m.name)
        };
        if let Some(ns) = check_env_range(m.normal_scale, 0.0, 10.0, "normalScale")? {
            pbr.normal_scale = ns;
        }
        if m.subsurface > 1e-4 || m.subsurface < 0.0 || !m.subsurface.is_finite() {
            pbr.subsurface = check_env_range(Some(m.subsurface), 0.0, 1.0, "subsurface")?.unwrap_or(0.0);
        }
        if let Some(sc) = m.subsurface_color {
            pbr.subsurface_color = [sc[0].clamp(0.0, 1.0), sc[1].clamp(0.0, 1.0), sc[2].clamp(0.0, 1.0)];
        }
        if let Some(sr) = m.subsurface_radius {
            if !Vec3::from_array(sr).is_finite() || sr[0] < 0.0 || sr[1] < 0.0 || sr[2] < 0.0 {
                return Err(IoError::InvalidSceneIr("material subsurfaceRadius invalid".into()));
            }
            pbr.subsurface_radius = sr;
        }
        if let Some(ccr) = m.clearcoat_roughness {
            pbr.clearcoat_roughness = ccr.clamp(0.0, 1.0);
        }
        if let Some(sr) = m.sheen_roughness {
            pbr.sheen_roughness = sr.clamp(0.0, 1.0);
        }
        if let Some(sf) = m.specular_factor {
            pbr.specular_factor = sf.clamp(0.0, 1.0);
        }
        if let Some(sc) = m.specular_color {
            pbr.specular_color = sc;
        }
        if m.iridescence > 1e-4 {
            pbr.iridescence = m.iridescence.clamp(0.0, 1.0);
            if let Some(iior) = m.iridescence_ior {
                pbr.iridescence_ior = iior.clamp(1.0, 2.5);
            }
            if let Some(ith) = m.iridescence_thickness {
                pbr.iridescence_thickness_nm = ith.clamp(0.0, 1200.0);
            }
        }
        if let Some(ac) = m.attenuation_color {
            pbr.absorption_color = [
                ac[0].clamp(0.0, 1.0),
                ac[1].clamp(0.0, 1.0),
                ac[2].clamp(0.0, 1.0),
            ];
        }
        if let Some(ad) = m.attenuation_distance
            && ad.is_finite()
            && ad > 1e-4
        {
            let thick = m
                .thickness_factor
                .filter(|v| v.is_finite() && *v > 1e-4)
                .unwrap_or(1.0);
            pbr.absorption_distance = (ad / thick).clamp(0.001, 1000.0);
        }
        if let Some(khr_disp) = m.dispersion
            && khr_disp.is_finite()
            && khr_disp > 0.0
        {
            pbr.dispersion = (((pbr.ior - 1.0).max(0.05) * khr_disp) / 40.0).clamp(0.0, 0.20);
        }
        scene.materials.insert(mid, pbr);
        mat_map.push((m.id.as_str(), mid));
    }
    crate::svg_blueprint::heapsort_by(&mut mat_map, |a, b| a.0 > b.0);

    // 5. Nodes (Pass 1: allocate entities & meshes)
    let mut node_map: Vec<(&str, EntityId)> = Vec::with_capacity(ir.nodes.len());
    let mut pending_parents: Vec<(EntityId, &str)> = Vec::new();

    for n in &ir.nodes {
        let eid = match parse_prefixed_id(&n.id, "node_") {
            Some(num) if num > 0 && !scene.entities.contains_key(&EntityId(num)) => {
                scene.reserve_id_above(num);
                EntityId(num)
            }
            _ => scene.alloc_entity_id(),
        };

        let transform = Transform {
            translation: Vec3::from_array(n.position),
            rotation: Quat::from_xyzw(
                n.rotation_quat[0],
                n.rotation_quat[1],
                n.rotation_quat[2],
                n.rotation_quat[3],
            ),
            scale: Vec3::from_array(n.scale),
        };
        transform.validate().map_err(|e| {
            IoError::InvalidSceneIr(format!("node '{}' invalid transform: {e}", n.id))
        })?;
        let transform = Transform {
            rotation: transform.rotation.normalize(),
            ..transform
        };

        let (primitive, mesh_opt) = reconstruct_geometry(&n.geometry)?;
        let mesh_id = mesh_opt.map(|m| scene.add_mesh(format!("{}_Mesh", n.name), m));

        let material_id = match &n.material_id {
            Some(mid_str) => {
                let idx = mat_map
                    .binary_search_by_key(&mid_str.as_str(), |&(k, _)| k)
                    .map_err(|_| {
                        IoError::InvalidSceneIr(format!(
                            "node '{}' references unknown materialId '{}'",
                            n.id, mid_str
                        ))
                    })?;
                Some(mat_map[idx].1)
            }
            None => None,
        };

        let rigid_body = n.physics.as_ref().map(|p| {
            let half_extents = [
                ((n.geometry.bounds_max[0] - n.geometry.bounds_min[0]) * 0.5)
                    .abs()
                    .max(0.05),
                ((n.geometry.bounds_max[1] - n.geometry.bounds_min[1]) * 0.5)
                    .abs()
                    .max(0.05),
                ((n.geometry.bounds_max[2] - n.geometry.bounds_min[2]) * 0.5)
                    .abs()
                    .max(0.05),
            ];
            let collider = if n.geometry.kind == BaryGeometryKind::Sphere {
                ColliderShape::Sphere {
                    radius: half_extents[0],
                }
            } else {
                ColliderShape::Box { half_extents }
            };
            RigidBodyState {
                motion: if p.body_type.eq_ignore_ascii_case("static") {
                    BodyMotion::Static
                } else {
                    BodyMotion::Dynamic
                },
                collider,
                mass: p.mass.max(0.0),
                ..RigidBodyState::default()
            }
        });

        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: n.name.clone(),
                parent: None,
                transform,
                mesh_id,
                material_id,
                primitive,
                geo_node_graph: None,
                rig: None,
                rigid_body,
                cloth: None,
                visible: n.visible,
                locked: false,
                tags: n.tags.clone(),
                metadata: {
                    let mut meta = JsonMap::new();
                    meta.insert("baryIrNodeId".into(), Value::String(n.id.clone()));
                    meta.insert("grounded".into(), Value::Bool(n.grounded));
                    Value::Object(meta)
                },
            },
        );
        node_map.push((n.id.as_str(), eid));
        if let Some(ref pid) = n.parent_id {
            pending_parents.push((eid, pid.as_str()));
        }
    }
    crate::svg_blueprint::heapsort_by(&mut node_map, |a, b| a.0 > b.0);

    // Pass 2: wire parents through cycle-safe `Scene::set_parent`
    for (child_id, parent_str) in pending_parents {
        let p_idx = node_map
            .binary_search_by_key(&parent_str, |&(k, _)| k)
            .map_err(|_| {
                IoError::InvalidSceneIr(format!(
                    "entity {child_id} references unknown parentId '{parent_str}'"
                ))
            })?;
        let parent_id = node_map[p_idx].1;
        scene
            .set_parent(child_id, Some(parent_id))
            .map_err(|e| IoError::InvalidSceneIr(e.to_string()))?;
    }

    #[inline(never)]
    fn ir_clip_err(clip_id: &str, detail: &str) -> IoError {
        IoError::InvalidSceneIr(format!("animation clip '{clip_id}' {detail}"))
    }

    // 6. Optional Keyframe Animation Clips (validate all clips; load primary clip into `scene.animation`)
    for (clip_idx, clip) in ir.animations.iter().enumerate() {
        if !clip.duration.is_finite() || clip.duration < 0.0 {
            return Err(ir_clip_err(&clip.id, "has invalid duration"));
        }
        if clip_idx == 0 {
            scene.animation.duration = clip.duration;
            scene.animation.looping = clip.looping.unwrap_or(true);
            scene.animation.tracks.clear();
        }
        for ch in &clip.channels {
            let n_idx = node_map
                .binary_search_by_key(&ch.node_id.as_str(), |&(k, _)| k)
                .map_err(|_| ir_clip_err(&clip.id, "references unknown nodeId"))?;
            let entity_id = node_map[n_idx].1;
            let stride = if ch.path == BaryAnimationPath::Rotation { 4 } else { 3 };
            if ch.times.is_empty() || ch.times.iter().any(|t| !t.is_finite()) {
                return Err(ir_clip_err(&clip.id, "has empty or non-finite times"));
            }
            for w in ch.times.windows(2) {
                if w[1] < w[0] {
                    return Err(ir_clip_err(&clip.id, "times must be monotonically non-decreasing"));
                }
            }
            if ch.values.len() != ch.times.len() * stride || ch.values.iter().any(|v| !v.is_finite()) {
                return Err(ir_clip_err(&clip.id, "has mismatched or non-finite values"));
            }
            if clip_idx == 0 {
                let interp = match ch.interpolation.unwrap_or(BaryAnimationInterpolation::Linear) {
                    BaryAnimationInterpolation::Step => InterpolationMode::Step,
                    BaryAnimationInterpolation::Linear => InterpolationMode::Linear,
                    BaryAnimationInterpolation::Cubic => InterpolationMode::CubicBezier,
                };
                let target = match ch.path {
                    BaryAnimationPath::Translation => TrackTarget::EntityTranslation { entity_id },
                    BaryAnimationPath::Rotation => TrackTarget::EntityRotationEuler { entity_id },
                    BaryAnimationPath::Scale => TrackTarget::EntityScale { entity_id },
                };
                for (ki, &t) in ch.times.iter().enumerate() {
                    let base = ki * stride;
                    let value = match ch.path {
                        BaryAnimationPath::Translation | BaryAnimationPath::Scale => {
                            [ch.values[base], ch.values[base + 1], ch.values[base + 2], 0.0]
                        }
                        BaryAnimationPath::Rotation => {
                            let raw_q = Quat::from_xyzw(
                                ch.values[base],
                                ch.values[base + 1],
                                ch.values[base + 2],
                                ch.values[base + 3],
                            );
                            let q = if raw_q.length_squared() > 1e-12 {
                                raw_q.normalize()
                            } else {
                                Quat::IDENTITY
                            };
                            let euler = Transform {
                                translation: Vec3::ZERO,
                                rotation: q,
                                scale: Vec3::ONE,
                            }
                            .euler_deg();
                            [euler.x, euler.y, euler.z, 0.0]
                        }
                    };
                    scene.animation.add_keyframe(
                        target.clone(),
                        Keyframe {
                            time: t,
                            value,
                            interpolation: interp,
                        },
                    );
                }
            }
        }
    }

    scene.bump_version();
    Ok(scene)
}

/// Export a `Scene` directly to a canonical deterministic `.bary.json` string.
pub fn export_bary_ir_json(scene: &Scene) -> Result<String, IoError> {
    export_scene_to_bary_ir(scene).to_canonical_json()
}

/// Parse a `bary.scene.v1` JSON string and import it into a `Scene`.
pub fn import_bary_ir_json(json_str: &str) -> Result<Scene, IoError> {
    let ir: BarySceneIR = serde_json::from_slice(json_str.as_bytes())?;
    import_bary_ir_to_scene(&ir)
}

/// Write a `Scene` to a `.bary.json` file on disk.
pub fn export_bary_ir_file(scene: &Scene, path: impl AsRef<Path>) -> Result<BarySceneIR, IoError> {
    let ir = export_scene_to_bary_ir(scene);
    let json = ir.to_canonical_json()?;
    if let Some(parent) = path.as_ref().parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, json)?;
    Ok(ir)
}

/// Read a `.bary.json` file from disk into a `Scene`.
pub fn import_bary_ir_file(path: impl AsRef<Path>) -> Result<Scene, IoError> {
    let data = std::fs::read_to_string(path)?;
    import_bary_ir_json(&data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bary_ir_v1_khr_pbr_unlit_sheen_anisotropy_roundtrip() {
        let mut scene = Scene::new_empty("KhrIrParity");
        let mut velvet = PbrMaterial::default_clay(MaterialId(0), "VelvetAniso");
        velvet.base_color = [0.2, 0.05, 0.25, 1.0];
        velvet.sheen = 0.8;
        velvet.sheen_tint = [1.0, 0.75, 0.9];
        velvet.sheen_roughness = 0.26;
        velvet.anisotropy = 0.65;
        velvet.anisotropy_rotation = 0.4;
        velvet.clearcoat = 0.5;
        velvet.clearcoat_roughness = 0.07;
        velvet.specular_factor = 0.65;
        velvet.specular_color = [1.0, 0.5, 0.25];
        velvet.iridescence = 0.85;
        velvet.iridescence_ior = 1.55;
        velvet.iridescence_thickness_nm = 480.0;
        scene.add_material(velvet);

        let mut hud = PbrMaterial::default_clay(MaterialId(0), "UnlitHud");
        hud.base_color = [0.1, 0.95, 0.7, 1.0];
        hud.unlit = true;
        scene.add_material(hud);

        let mut glass = PbrMaterial::default_clay(MaterialId(0), "EmeraldGlass");
        glass.base_color = [0.95, 1.0, 0.96, 1.0];
        glass.roughness = 0.04;
        glass.ior = 1.54;
        glass.transmission = 0.96;
        glass.absorption_color = [0.16, 0.86, 0.44];
        glass.absorption_distance = 0.35;
        glass.dispersion = 0.045;
        scene.add_material(glass);

        let json = export_bary_ir_json(&scene).expect("export ir json");
        assert!(json.contains("\"unlit\": true"));
        assert!(json.contains("\"sheenColor\""));
        assert!(json.contains("\"anisotropy\""));
        assert!(json.contains("\"thicknessFactor\""));
        assert!(json.contains("\"attenuationDistance\""));
        assert!(json.contains("\"attenuationColor\""));
        assert!(json.contains("\"dispersion\""));

        let imported = import_bary_ir_json(&json).expect("import ir json");
        let v = imported.materials.values().find(|m| m.name == "VelvetAniso").unwrap();
        assert!((v.sheen - 0.8).abs() < 1e-3);
        assert!((v.sheen_tint[1] - 0.75).abs() < 1e-2);
        assert!((v.sheen_roughness - 0.26).abs() < 1e-3);
        assert!((v.anisotropy - 0.65).abs() < 1e-3);
        assert!((v.anisotropy_rotation - 0.4).abs() < 1e-3);
        assert!((v.clearcoat - 0.5).abs() < 1e-3);
        assert!((v.specular_factor - 0.65).abs() < 1e-3);
        assert!((v.specular_color[1] - 0.5).abs() < 1e-3);
        assert!((v.iridescence - 0.85).abs() < 1e-3);
        assert!((v.iridescence_ior - 1.55).abs() < 1e-3);
        assert!((v.iridescence_thickness_nm - 480.0).abs() < 1e-2);

        let h = imported.materials.values().find(|m| m.name == "UnlitHud").unwrap();
        assert!(h.unlit);

        let g = imported.materials.values().find(|m| m.name == "EmeraldGlass").unwrap();
        assert!((g.transmission - 0.96).abs() < 1e-3);
        assert!((g.absorption_color[0] - 0.16).abs() < 1e-3);
        assert!((g.absorption_color[1] - 0.86).abs() < 1e-3);
        assert!((g.absorption_distance - 0.35).abs() < 1e-3);
        assert!((g.dispersion - 0.045).abs() < 1e-3);
    }

    #[test]
    fn bary_ir_v1_keyframe_animation_tracks_roundtrip_and_validation() {
        let mut scene = Scene::new_empty("AnimIRParity");
        let spec = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] };
        let eid = scene.create_primitive_entity("Rotor", spec, Transform::IDENTITY, None, vec![]);
        scene.animation.duration = 2.0;
        scene.animation.looping = true;
        scene.animation.add_keyframe(
            TrackTarget::EntityTranslation { entity_id: eid },
            Keyframe { time: 0.0, value: [0.0, 0.5, 0.0, 0.0], interpolation: InterpolationMode::CubicBezier },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityTranslation { entity_id: eid },
            Keyframe { time: 2.0, value: [4.0, 2.5, -1.0, 0.0], interpolation: InterpolationMode::CubicBezier },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 0.0, value: [0.0, 0.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 2.0, value: [0.0, 90.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityScale { entity_id: eid },
            Keyframe { time: 0.0, value: [1.0, 1.0, 1.0, 0.0], interpolation: InterpolationMode::Step },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityScale { entity_id: eid },
            Keyframe { time: 1.0, value: [2.0, 2.0, 2.0, 0.0], interpolation: InterpolationMode::Step },
        );

        let ir = export_scene_to_bary_ir(&scene);
        assert_eq!(ir.animations.len(), 1);
        assert_eq!(ir.animations[0].channels.len(), 3);
        assert_eq!(ir.animations[0].looping, Some(true));
        let json = ir.to_canonical_json().expect("serialize animated ir");
        assert!(json.contains("\"animations\""));
        assert!(json.contains("\"interpolation\": \"cubic\""));
        assert!(json.contains("\"loop\": true"));

        let mut imported = import_bary_ir_json(&json).expect("import animated ir");
        assert_eq!(imported.animation.tracks.len(), 3);
        assert!((imported.animation.duration - 2.0).abs() < 1e-4);
        assert!(imported.animation.looping);
        imported.evaluate_animation(1.0);
        let ent = imported.entities.values().find(|e| e.name == "Rotor").unwrap();
        assert!((ent.transform.translation.x - 2.0).abs() < 1e-3);
        assert!((ent.transform.translation.y - 1.5).abs() < 1e-3);
        assert!((ent.transform.euler_deg().y - 45.0).abs() < 0.25);
        assert!((ent.transform.scale.x - 2.0).abs() < 1e-3);

        // Reject malformed channel stride cleanly
        let mut bad_ir = ir.clone();
        bad_ir.animations[0].channels[0].values.pop();
        assert!(import_bary_ir_to_scene(&bad_ir).is_err());
    }

    #[test]
    fn bary_ir_v1_and_glb_preserve_rect_and_disk_area_lights() {
        let mut scene = Scene::new_empty("AreaLightsParity");
        scene.lights.clear();
        let mut rect = Light::rect_area(
            LightId(1),
            "KeySoftbox",
            Vec3::new(2.0, 3.0, 2.0),
            Vec3::ZERO,
            [2.2, 1.4],
            [1.0, 0.95, 0.88],
            12.0,
            false,
        );
        rect.spread_deg = 110.0;
        let disk = Light::disk_area(
            LightId(2),
            "BeautyDish",
            Vec3::new(-2.0, 2.5, 1.5),
            Vec3::ZERO,
            1.3,
            [0.82, 0.90, 1.0],
            8.5,
            false,
        );
        scene.lights.insert(rect.id, rect);
        scene.lights.insert(disk.id, disk);
        scene.create_primitive_entity(
            "HeroCube",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::IDENTITY,
            None,
            vec![],
        );

        // 1. BarySceneIR v1 round-trip
        let ir = export_scene_to_bary_ir(&scene);
        let json = ir.to_canonical_json().expect("serialize area ir");
        assert!(json.contains("\"kind\": \"rectArea\""));
        assert!(json.contains("\"kind\": \"diskArea\""));
        assert!(json.contains("\"spreadDeg\": 110.0"));

        let imported = import_bary_ir_json(&json).expect("import area ir");
        let ir_rect = imported.lights.values().find(|l| l.name == "KeySoftbox").expect("rect light");
        assert_eq!(ir_rect.kind, LightKind::RectArea);
        assert!((ir_rect.size[0] - 2.2).abs() < 1e-3 && (ir_rect.size[1] - 1.4).abs() < 1e-3);
        assert!((ir_rect.spread_deg - 110.0).abs() < 1e-3);
        let ir_disk = imported.lights.values().find(|l| l.name == "BeautyDish").expect("disk light");
        assert_eq!(ir_disk.kind, LightKind::DiskArea);
        assert!((ir_disk.size[0] - 1.3).abs() < 1e-3);

        // 2. glTF 2.0 binary (.glb) export + lossless area light recovery
        #[cfg(feature = "full-io")]
        {
            let glb = crate::gltf_io::export_glb_bytes(&scene).expect("export glb with area lights");
            let mut glb_scene = Scene::new_empty("GlbAreaImport");
            glb_scene.lights.clear();
            crate::gltf_io::import_gltf_bytes(&mut glb_scene, &glb, None)
                .expect("import glb with area lights");
            let g_rect = glb_scene.lights.values().find(|l| l.name == "KeySoftbox").expect("glb rect light");
            assert_eq!(g_rect.kind, LightKind::RectArea);
            assert!((g_rect.size[0] - 2.2).abs() < 1e-3 && (g_rect.size[1] - 1.4).abs() < 1e-3);
            assert!((g_rect.spread_deg - 110.0).abs() < 1e-3);
            let g_disk = glb_scene.lights.values().find(|l| l.name == "BeautyDish").expect("glb disk light");
            assert_eq!(g_disk.kind, LightKind::DiskArea);
            assert!((g_disk.size[0] - 1.3).abs() < 1e-3);
        }

        // 3. Orthographic camera BarySceneIR + glTF 2.0 round-trip
        scene.active_camera_mut().ortho_half_height = 6.25;
        let o_ir = export_scene_to_bary_ir(&scene);
        let o_json = o_ir.to_canonical_json().expect("serialize ortho ir");
        assert!(o_json.contains("\"projection\": \"orthographic\""));
        assert!(o_json.contains("\"orthoHalfHeight\": 6.25"));
        let o_imp = import_bary_ir_json(&o_json).expect("import ortho ir");
        assert!(o_imp.active_camera().is_orthographic());
        assert!((o_imp.active_camera().ortho_half_height - 6.25).abs() < 1e-3);

        #[cfg(feature = "full-io")]
        {
            let o_glb = crate::gltf_io::export_glb_bytes(&scene).expect("export ortho glb");
            let mut o_glb_scene = Scene::new_empty("GlbOrthoImport");
            crate::gltf_io::import_gltf_bytes(&mut o_glb_scene, &o_glb, None)
                .expect("import ortho glb");
            assert!(o_glb_scene.active_camera().is_orthographic());
            assert!((o_glb_scene.active_camera().ortho_half_height - 6.25).abs() < 1e-3);
        }
    }

    #[test]
    fn bary_ir_v1_and_html_preserve_mesh_inline_color0_vertex_colors() {
        let mut scene = Scene::new_empty("VertexColorIR");
        let mut v0 = Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Z, Vec2::ZERO);
        v0.color = [1.0, 0.1, 0.1, 1.0];
        let mut v1 = Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Z, Vec2::X);
        v1.color = [0.1, 1.0, 0.1, 0.75];
        let mut v2 = Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Z, Vec2::Y);
        v2.color = [0.1, 0.1, 1.0, 0.5];
        let mesh = TriMesh::from_parts(vec![v0, v1, v2], vec![0, 1, 2]);
        let mesh_id = scene.add_mesh("ColoredTri_Mesh", mesh);
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: "ColoredTri".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(mesh_id),
                material_id: None,
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: serde_json::json!({}),
            },
        );

        let json = export_bary_ir_json(&scene).expect("export vertex-colored IR");
        assert!(json.contains("\"colors\""));
        let restored = import_bary_ir_json(&json).expect("import vertex-colored IR");
        let eid = restored.find_entity_by_name("ColoredTri").unwrap();
        let rmesh = &restored.meshes[&restored.entities[&eid].mesh_id.unwrap()].mesh;
        assert!((rmesh.vertices[0].color[0] - 1.0).abs() < 1e-4);
        assert!((rmesh.vertices[1].color[1] - 1.0).abs() < 1e-4);
        assert!((rmesh.vertices[1].color[3] - 0.75).abs() < 1e-4);
        assert!((rmesh.vertices[2].color[2] - 1.0).abs() < 1e-4);
        assert!((rmesh.vertices[2].color[3] - 0.5).abs() < 1e-4);

        // Also verify 3-component RGB params.colors (authored by TS/external tools) defaults alpha to 1.0
        let mut rgb_ir = export_scene_to_bary_ir(&scene);
        rgb_ir.nodes[0]
            .geometry
            .params
            .as_mut()
            .unwrap()
            .insert(
                "colors".into(),
                serde_json::json!([0.9, 0.2, 0.1, 0.2, 0.8, 0.3, 0.1, 0.3, 0.95]),
            );
        let rgb_restored = import_bary_ir_to_scene(&rgb_ir).expect("import RGB vertex colors");
        let rgb_eid = rgb_restored.find_entity_by_name("ColoredTri").unwrap();
        let rgb_mesh = &rgb_restored.meshes[&rgb_restored.entities[&rgb_eid].mesh_id.unwrap()].mesh;
        assert!((rgb_mesh.vertices[0].color[0] - 0.9).abs() < 1e-4);
        assert!((rgb_mesh.vertices[2].color[3] - 1.0).abs() < 1e-4);

        // Standalone zero-CDN HTML viewer stays < 40 KB and includes COLOR_0 multiplication
        let html = crate::web_export::export_scene_to_bary_web_html(&scene, "Vertex Color Test")
            .expect("export html");
        assert!(html.len() < 40_960, "expected < 40 KB, got {} B", html.len());
        assert!(html.contains("\"colors\""));
        assert!(html.contains("bc[0]*(vc?vc[0]:1)"));
    }

    #[test]
    fn bary_ir_v1_and_html_preserve_environment_tone_mapping() {
        for (tm, expected_str) in [
            (ToneMapper::AgxPunchy, "agx-punchy"),
            (ToneMapper::AgxBase, "agx"),
            (ToneMapper::AcesFilmic, "aces"),
            (ToneMapper::Neutral, "neutral"),
        ] {
            let mut scene = Scene::new_empty("ToneMapIR");
            scene.environment.tone_mapper = tm;
            let json = export_bary_ir_json(&scene).expect("export tone_mapper IR");
            assert!(
                json.contains(&format!("\"toneMapping\": \"{expected_str}\"")),
                "missing toneMapping {expected_str} in {json}"
            );
            let restored = import_bary_ir_json(&json).expect("import tone_mapper IR");
            assert_eq!(restored.environment.tone_mapper, tm);
        }

        let mut scene = Scene::new_empty("HtmlToneMap");
        scene.environment.tone_mapper = ToneMapper::AcesFilmic;
        let html = crate::web_export::export_scene_to_bary_web_html(&scene, "ToneMap HTML")
            .expect("export html");
        assert!(html.len() < 40_960, "expected < 40 KB, got {} B", html.len());
        assert!(html.contains("id=\"btnTm\""));
        assert!(html.contains("fn toneMap("));
        assert!(html.contains("\"toneMapping\":\"aces\""));
    }

    #[test]
    fn bary_ir_v1_preserves_atmospheric_fog() {
        let mut scene = Scene::new_empty("FogIR");
        scene.environment.fog_albedo = [0.22, 0.58, 0.78];
        scene.environment.fog_density = 0.045;

        let json = export_bary_ir_json(&scene).expect("export fog IR");
        assert!(json.contains("\"fogColor\""));
        assert!(json.contains("\"fogDensity\""));

        let restored = import_bary_ir_json(&json).expect("import fog IR");
        assert!((restored.environment.fog_density - 0.045).abs() < 1e-5);
        assert!((restored.environment.fog_albedo[0] - 0.22).abs() < 1e-4);
        assert!((restored.environment.fog_albedo[2] - 0.78).abs() < 1e-4);

        // Zero-density scene cleanly omits optional fog fields
        let clear = Scene::new_empty("ClearIR");
        let clear_json = export_bary_ir_json(&clear).expect("export clear IR");
        assert!(!clear_json.contains("\"fogDensity\""));

        // Negative fogDensity is rejected cleanly
        let bad = json.replace("0.045", "-0.1");
        assert!(import_bary_ir_json(&bad).is_err());

        // Height-fog & post-process optics fields round-trip bidirectionally (v2.5.50 parity)
        scene.environment.fog_height_falloff = 0.18;
        scene.environment.fog_anisotropy = 0.66;
        scene.environment.bloom_intensity = 0.24;
        scene.environment.bloom_threshold = 1.25;
        scene.environment.vignette = 0.16;
        let opt_json = export_bary_ir_json(&scene).expect("export optics IR");
        assert!(opt_json.contains("\"fogHeightFalloff\""));
        assert!(opt_json.contains("\"fogAnisotropy\""));
        assert!(opt_json.contains("\"bloomIntensity\""));
        assert!(opt_json.contains("\"bloomThreshold\""));
        assert!(opt_json.contains("\"vignette\""));
        let opt_restored = import_bary_ir_json(&opt_json).expect("import optics IR");
        assert!((opt_restored.environment.fog_height_falloff - 0.18).abs() < 1e-4);
        assert!((opt_restored.environment.fog_anisotropy - 0.66).abs() < 1e-4);
        assert!((opt_restored.environment.bloom_intensity - 0.24).abs() < 1e-4);
        assert!((opt_restored.environment.bloom_threshold - 1.25).abs() < 1e-4);
        assert!((opt_restored.environment.vignette - 0.16).abs() < 1e-4);
        let bad_vig = opt_json.replace("0.16", "1.8");
        assert!(import_bary_ir_json(&bad_vig).is_err());
    }

    #[test]
    fn bary_ir_v1_preserves_cinema_optics_and_nishita_sun() {
        let mut scene = Scene::new_empty("CinemaSunIR");
        scene.environment.sky_model = SkyModel::NishitaPhysical;
        scene.environment.chromatic_aberration = 0.012;
        scene.environment.film_grain = 0.08;
        scene.environment.sun_elevation_deg = 14.5;
        scene.environment.sun_azimuth_deg = 128.0;
        scene.environment.background_rotation = 1.25;

        let json = export_bary_ir_json(&scene).expect("export cinema optics & Nishita sun IR");
        assert!(json.contains("\"chromaticAberration\""));
        assert!(json.contains("\"filmGrain\""));
        assert!(json.contains("\"backgroundRotation\""));
        assert!(json.contains("\"sunElevationDeg\""));
        assert!(json.contains("\"sunAzimuthDeg\""));

        let restored = import_bary_ir_json(&json).expect("import cinema optics & Nishita sun IR");
        assert_eq!(restored.environment.sky_model, SkyModel::NishitaPhysical);
        assert!((restored.environment.chromatic_aberration - 0.012).abs() < 1e-5);
        assert!((restored.environment.film_grain - 0.08).abs() < 1e-5);
        assert!((restored.environment.background_rotation - 1.25).abs() < 1e-5);
        assert!((restored.environment.sun_elevation_deg - 14.5).abs() < 1e-4);
        assert!((restored.environment.sun_azimuth_deg - 128.0).abs() < 1e-4);
        // Sun travel direction points downward (-Y) for positive elevation
        assert!(restored.environment.sun_direction.y < -0.2);

        // Cross-engine backgroundRotation (authored by bary-web) validates & imports cleanly
        let mut ir = export_scene_to_bary_ir(&scene);
        ir.environment.background_rotation = Some(-0.75);
        let rot_scene = import_bary_ir_to_scene(&ir).expect("valid negative backgroundRotation");
        assert!((rot_scene.environment.background_rotation - (-0.75)).abs() < 1e-5);

        // Reject out-of-range optics & sun angles
        let mut bad_ca = ir.clone();
        bad_ca.environment.chromatic_aberration = Some(0.2);
        assert!(import_bary_ir_to_scene(&bad_ca).is_err());

        let mut bad_grain = ir.clone();
        bad_grain.environment.film_grain = Some(1.5);
        assert!(import_bary_ir_to_scene(&bad_grain).is_err());

        let mut bad_rot = ir.clone();
        bad_rot.environment.background_rotation = Some(f32::NAN);
        assert!(import_bary_ir_to_scene(&bad_rot).is_err());

        let mut bad_el = ir.clone();
        bad_el.environment.sun_elevation_deg = Some(95.0);
        assert!(import_bary_ir_to_scene(&bad_el).is_err());

        let mut bad_az = ir;
        bad_az.environment.sun_azimuth_deg = Some(400.0);
        assert!(import_bary_ir_to_scene(&bad_az).is_err());
    }

    #[test]
    fn bary_ir_v1_roundtrips_camera_thin_lens_dof_and_validates_bounds() {
        let mut scene = Scene::new_empty("CameraDofIrParity");
        {
            let cam = scene.active_camera_mut();
            cam.fov_y_deg = 40.0;
            cam.dof_focus_distance = 4.5;
            let focal_mm = 12.0 / (20.0f32.to_radians()).tan();
            cam.dof_aperture = Camera::f_stop_to_aperture_radius(2.0, focal_mm);
        }
        let json = export_bary_ir_json(&scene).expect("export camera DoF IR");
        assert!(json.contains("\"dofFocusDistance\""));
        assert!(json.contains("\"dofFStop\""));

        let restored = import_bary_ir_json(&json).expect("import camera DoF IR");
        let rc = restored.active_camera();
        assert!((rc.dof_focus_distance - 4.5).abs() < 1e-4);
        let focal_mm = 12.0 / (rc.fov_y_deg.to_radians() * 0.5).tan();
        let f_stop = Camera::aperture_radius_to_f_stop(rc.dof_aperture, focal_mm);
        assert!((f_stop - 2.0).abs() < 1e-3, "expected f/2.0 round-trip, got {f_stop}");

        // Reject invalid DoF ranges
        let mut bad_focus = export_scene_to_bary_ir(&scene);
        bad_focus.cameras[0].dof_focus_distance = Some(0.0);
        assert!(import_bary_ir_to_scene(&bad_focus).is_err());

        let mut bad_fstop = export_scene_to_bary_ir(&scene);
        bad_fstop.cameras[0].dof_f_stop = Some(0.2);
        assert!(import_bary_ir_to_scene(&bad_fstop).is_err());

        bad_fstop.cameras[0].dof_f_stop = Some(128.0);
        assert!(import_bary_ir_to_scene(&bad_fstop).is_err());
    }

    #[test]
    fn bary_ir_v1_roundtrips_physical_light_units_and_rejects_invalid() {
        let mut scene = Scene::new_empty("PhysicalLightUnitsIR");
        let mut sun = Light::directional(LightId(1), "GltfSun", Vec3::new(-0.4, -0.8, -0.4), [1.0; 3], 2049.0);
        sun.unit = LightUnit::Lux;
        scene.lights.insert(sun.id, sun);
        let mut bulb = Light::point(LightId(2), "GltfBulb", Vec3::new(2.0, 3.0, 2.0), [1.0, 0.95, 0.9], 800.0, 25.0);
        bulb.unit = LightUnit::Candela;
        scene.lights.insert(bulb.id, bulb);
        let mut softbox = Light::rect_area(
            LightId(3),
            "StudioSoftbox",
            Vec3::new(-2.0, 3.0, 2.0),
            Vec3::ZERO,
            [2.0, 1.5],
            [1.0; 3],
            150.0,
            false,
        );
        softbox.unit = LightUnit::Watts;
        scene.lights.insert(softbox.id, softbox);

        let json = export_bary_ir_json(&scene).expect("export physical light units IR");
        assert!(json.contains("\"unit\":\"lux\"") || json.contains("\"unit\": \"lux\""));
        assert!(json.contains("\"unit\":\"candela\"") || json.contains("\"unit\": \"candela\""));
        assert!(json.contains("\"unit\":\"watts\"") || json.contains("\"unit\": \"watts\""));

        let restored = import_bary_ir_json(&json).expect("import physical light units IR");
        assert_eq!(restored.lights.len(), 3);
        let units: Vec<LightUnit> = restored.lights.values().map(|l| l.unit).collect();
        assert!(units.contains(&LightUnit::Lux));
        assert!(units.contains(&LightUnit::Candela));
        assert!(units.contains(&LightUnit::Watts));

        let mut bad_ir = export_scene_to_bary_ir(&scene);
        bad_ir.lights[0].unit = Some("lumens".to_string());
        assert!(import_bary_ir_to_scene(&bad_ir).is_err());
    }

    #[test]
    fn bary_ir_v1_roundtrips_normal_scale_and_anisotropy_texture_and_validates() {
        let mut scene = Scene::new_empty("NormalScaleAndAnisoTexIR");
        let nrm_id = scene.add_texture(bary_scene::TextureData::solid_color(
            bary_scene::TextureId(0),
            "NrmMap",
            [128, 128, 255, 255],
            false,
        ));
        let aniso_id = scene.add_texture(bary_scene::TextureData::solid_color(
            bary_scene::TextureId(0),
            "AnisoMap",
            [255, 128, 200, 255],
            false,
        ));
        let mut mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "BrushedPlate");
        mat.metallic = 1.0;
        mat.roughness = 0.22;
        mat.anisotropy = 0.75;
        mat.normal_scale = 1.65;
        mat.normal_texture = Some(nrm_id);
        mat.anisotropy_texture = Some(aniso_id);
        scene.add_material(mat);

        let json = export_bary_ir_json(&scene).expect("export normalScale + anisotropyTextureId IR");
        assert!(json.contains("\"normalScale\""));
        assert!(json.contains("\"anisotropyTextureId\""));

        let restored = import_bary_ir_json(&json).expect("import normalScale + anisotropyTextureId IR");
        let rm = restored
            .materials
            .values()
            .find(|m| m.name == "BrushedPlate")
            .expect("BrushedPlate material");
        assert!((rm.normal_scale - 1.65).abs() < 1e-4);
        assert!(rm.normal_texture.is_some());
        assert!(rm.anisotropy_texture.is_some());

        // Reject out-of-range normalScale and dangling anisotropyTextureId
        let mut bad = export_scene_to_bary_ir(&scene);
        bad.materials.last_mut().unwrap().normal_scale = Some(25.0);
        assert!(import_bary_ir_to_scene(&bad).is_err());

        let mut dangling = export_scene_to_bary_ir(&scene);
        dangling.materials.last_mut().unwrap().anisotropy_texture_id = Some("tex_missing".into());
        assert!(import_bary_ir_to_scene(&dangling).is_err());
    }

    #[test]
    fn bary_ir_v1_roundtrips_subsurface_scattering_and_validates() {
        let mut scene = Scene::new_empty("SubsurfaceIR");
        let mut wax = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "JadeWax");
        wax.subsurface = 0.85;
        wax.subsurface_color = [0.22, 0.88, 0.45];
        wax.subsurface_radius = [0.4, 1.0, 0.35];
        scene.add_material(wax);

        let json = export_bary_ir_json(&scene).expect("export SSS IR");
        assert!(json.contains("\"subsurface\""));
        assert!(json.contains("\"subsurfaceColor\""));
        assert!(json.contains("\"subsurfaceRadius\""));

        let restored = import_bary_ir_json(&json).expect("import SSS IR");
        let rm = restored.materials.values().find(|m| m.name == "JadeWax").unwrap();
        assert!((rm.subsurface - 0.85).abs() < 1e-4);
        assert!((rm.subsurface_color[1] - 0.88).abs() < 1e-4);
        assert!((rm.subsurface_radius[0] - 0.4).abs() < 1e-4);

        let mut bad = export_scene_to_bary_ir(&scene);
        bad.materials.last_mut().unwrap().subsurface = 1.5;
        assert!(import_bary_ir_to_scene(&bad).is_err());

        let mut bad_r = export_scene_to_bary_ir(&scene);
        bad_r.materials.last_mut().unwrap().subsurface_radius = Some([-0.1, 1.0, 1.0]);
        assert!(import_bary_ir_to_scene(&bad_r).is_err());
    }
}
