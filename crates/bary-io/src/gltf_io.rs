//! Hardened glTF 2.0 (`.glb` & `.gltf`) Importer and Exporter.
//!
//! Production conformance features:
//! - Full 4-map PBR texture round-trip with exact colorspace fidelity:
//!   `baseColorTexture` (sRGB), `normalTexture` (linear), `metallicRoughnessTexture` (linear),
//!   and `emissiveTexture` (sRGB).
//! - Full `KHR_texture_transform` (`offset`, `scale`, `rotation`, `texCoord`) support with
//!   isolated per-material UV baking (never contaminates shared meshes).
//! - Exact hierarchical negative-scale determinant factoring (`M = (M * F) * F`), preserving
//!   parent-child graphs, outward CCW winding, and normals on both import and export.
//! - Dirty real-world mesh resilience (Meshy / Tripo3D / Blender / Sketchfab): non-indexed meshes,
//!   triangle strips & fans, missing/degenerate normals, missing UVs, vertex colors, and
//!   degenerate/collinear sliver triangle stripping with zero panics.
//! - Full bounds-checked `accessor.sparse` patching (both WITH and WITHOUT base `bufferView`).
//! - Round-trip PBR material conformance: `doubleSided`, `alphaMode` (`OPAQUE`/`MASK`/`BLEND`),
//!   `alphaCutoff`, `KHR_materials_emissive_strength`, `KHR_materials_transmission`,
//!   `KHR_materials_ior`, and `KHR_materials_clearcoat`.
//! - Zero-panic defensive GLB/glTF framing, offset/overflow, and allocation-cap validation.

use crate::IoError;
#[cfg(feature = "full-io")]
use base64::Engine as _;
use bary_geo::{TriMesh, Vertex};
#[cfg(feature = "full-io")]
use bary_math::{Mat3, Quat, Vec2, Vec4};
use bary_math::{Mat4, Transform, Vec3};
#[cfg(feature = "full-io")]
use bary_scene::{Entity, InterpolationMode, Keyframe, Light, LightId, PbrMaterial, TextureData, TrackTarget};
use bary_scene::{AlphaMode, EntityId, LightKind, MaterialId, MeshId, Scene, TextureId};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::path::Path;

#[cfg(feature = "full-io")]
const MAX_ACCESSOR_ELEMENTS: usize = 25_000_000;
#[cfg(feature = "full-io")]
const MAX_BUFFER_BYTES: usize = 1024 * 1024 * 1024;
const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

#[cfg(not(feature = "full-io"))]
pub fn import_gltf(_scene: &mut Scene, _path: &Path) -> Result<Vec<EntityId>, IoError> {
    import_gltf_at_time(_scene, _path, None)
}

#[cfg(not(feature = "full-io"))]
pub fn import_gltf_at_time(
    _scene: &mut Scene,
    _path: &Path,
    _anim_time: Option<f32>,
) -> Result<Vec<EntityId>, IoError> {
    Err(IoError::UnsupportedFormat(
        "glTF/GLB import requires `bary` or `bary-pro` (`full-io` feature)".into(),
    ))
}

#[cfg(not(feature = "full-io"))]
pub fn import_gltf_bytes(
    _scene: &mut Scene,
    _bytes: &[u8],
    _base_dir: Option<&Path>,
) -> Result<Vec<EntityId>, IoError> {
    import_gltf_bytes_at_time(_scene, _bytes, _base_dir, None)
}

#[cfg(not(feature = "full-io"))]
pub fn import_gltf_bytes_at_time(
    _scene: &mut Scene,
    _bytes: &[u8],
    _base_dir: Option<&Path>,
    _anim_time: Option<f32>,
) -> Result<Vec<EntityId>, IoError> {
    Err(IoError::UnsupportedFormat(
        "glTF/GLB import requires `bary` or `bary-pro` (`full-io` feature)".into(),
    ))
}

#[cfg(feature = "full-io")]
pub use import_impl::{
    import_gltf, import_gltf_at_time, import_gltf_bytes, import_gltf_bytes_at_time,
};

#[cfg(feature = "full-io")]
mod import_impl {
    use super::*;

struct DecodedImage {
    name: String,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// Parsed `KHR_texture_transform` UV transformation (`M = T(offset) * R(rotation) * S(scale)`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct GltfUvTransform {
    offset: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    tex_coord: u32,
}

impl Default for GltfUvTransform {
    fn default() -> Self {
        Self {
            offset: [0.0, 0.0],
            scale: [1.0, 1.0],
            rotation: 0.0,
            tex_coord: 0,
        }
    }
}

impl GltfUvTransform {
    fn is_identity(&self) -> bool {
        self.offset == [0.0, 0.0] && self.scale == [1.0, 1.0] && self.rotation == 0.0
    }

    fn bits_key(&self) -> [u32; 6] {
        [
            self.offset[0].to_bits(),
            self.offset[1].to_bits(),
            self.scale[0].to_bits(),
            self.scale[1].to_bits(),
            self.rotation.to_bits(),
            self.tex_coord,
        ]
    }

    /// Official Khronos `KHR_texture_transform` transform:
    /// `matrix = translation(offset) * rotation(rotation) * scale(scale)`
    /// where `rotation = [[cos r, sin r, 0], [-sin r, cos r, 0], [0, 0, 1]]`.
    #[inline]
    fn apply(&self, uv: [f32; 2]) -> [f32; 2] {
        let su = uv[0] * self.scale[0];
        let sv = uv[1] * self.scale[1];
        let (s, c) = self.rotation.sin_cos();
        let u = su * c + sv * s + self.offset[0];
        let v = -su * s + sv * c + self.offset[1];
        [
            if u.is_finite() { u } else { 0.0 },
            if v.is_finite() { v } else { 0.0 },
        ]
    }
}

/// Import a glTF 2.0 (`.glb` or `.gltf`) asset from disk into `scene`.
pub fn import_gltf(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    import_gltf_at_time(scene, path, None)
}

pub fn import_gltf_at_time(
    scene: &mut Scene,
    path: &Path,
    anim_time: Option<f32>,
) -> Result<Vec<EntityId>, IoError> {
    let bytes = std::fs::read(path)?;
    import_gltf_bytes_at_time(scene, &bytes, path.parent(), anim_time)
}

/// Import a glTF 2.0 (`.glb` or `.gltf`) asset directly from memory bytes with strict bounds validation.
/// Guaranteed zero panics on truncated, corrupted, or adversarial inputs.
pub fn import_gltf_bytes(
    scene: &mut Scene,
    bytes: &[u8],
    base_dir: Option<&Path>,
) -> Result<Vec<EntityId>, IoError> {
    import_gltf_bytes_at_time(scene, bytes, base_dir, None)
}

/// Import a glTF 2.0 asset evaluating its skeletal/node animation pose at an explicit `anim_time` (seconds).
pub fn import_gltf_bytes_at_time(
    scene: &mut Scene,
    bytes: &[u8],
    base_dir: Option<&Path>,
    anim_time_override: Option<f32>,
) -> Result<Vec<EntityId>, IoError> {
    if bytes.is_empty() {
        return Err(IoError::Gltf("empty glTF/GLB input".into()));
    }

    // 1. Pre-validate GLB / JSON container framing & extract raw root JSON for extension parsing
    let mut root_json = prevalidate_and_extract_json(bytes)?;
    prevalidate_json_limits(&root_json)?;

    // 2. Parse glTF structure via `gltf::Gltf::from_slice`, tolerating:
    //    (a) modern KHR_* extensions Bary handles directly in `extensionsRequired`, and
    //    (b) Blender 5.x glTF exporter's invalid `"texCoord": -1` on UV-less textured materials.
    let parse_gltf_doc = |raw: &[u8], rjson: &Value| -> Result<gltf::Gltf, IoError> {
        match gltf::Gltf::from_slice(raw) {
            Ok(doc) => Ok(doc),
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("Unsupported extension") {
                    if let Some(reqs) = rjson.get("extensionsRequired").and_then(|v| v.as_array()) {
                        for r in reqs {
                            if let Some(name) = r.as_str()
                                && matches!(
                                    name,
                                    "KHR_draco_mesh_compression"
                                        | "EXT_meshopt_compression"
                                        | "KHR_mesh_quantization"
                                )
                            {
                                return Err(IoError::Gltf(format!(
                                    "unsupported required geometry extension: {name}"
                                )));
                            }
                        }
                    }
                    gltf::Gltf::from_slice_without_validation(raw)
                        .map_err(|e2| IoError::Gltf(e2.to_string()))
                } else {
                    Err(IoError::Gltf(msg))
                }
            }
        }
    };

    let gltf_doc = match parse_gltf_doc(bytes, &root_json) {
        Ok(doc) => doc,
        Err(orig_err) => {
            if sanitize_negative_gltf_indices(&mut root_json) {
                let patched = rebuild_sanitized_gltf_bytes(bytes, &root_json)?;
                parse_gltf_doc(&patched, &root_json)?
            } else {
                return Err(orig_err);
            }
        }
    };

    // 3. Load buffer payloads safely
    let buffers = load_buffers(&gltf_doc, base_dir)?;

    // 4. Decode images safely (embedded bufferViews, data URIs, or external relative files).
    //    We lazily register textures into `scene.textures` keyed by `(img_idx, srgb)` so that
    //    albedo/emissive maps are tagged sRGB while normal/metallic-roughness maps stay linear!
    let img_count = gltf_doc.images().len();
    let mut decoded_images: Vec<Option<DecodedImage>> = (0..img_count).map(|_| None).collect();
    for img in gltf_doc.images() {
        if let Ok(decoded) = load_image_safe(&img, &buffers, base_dir)
            && let Some(slot) = decoded_images.get_mut(img.index())
        {
            *slot = Some(decoded);
        }
    }
    let mut tex_cache: Vec<[Option<TextureId>; 2]> = vec![[None, None]; img_count];
    let mut resolve_tex = |scene: &mut Scene, img_idx: usize, srgb: bool| -> Option<TextureId> {
        let srgb_slot = usize::from(srgb);
        if let Some(tid) = tex_cache.get(img_idx).and_then(|pair| pair[srgb_slot]) {
            return Some(tid);
        }
        let decoded = decoded_images.get(img_idx)?.as_ref()?;
        let tid = scene.add_texture(TextureData {
            id: TextureId(0),
            name: decoded.name.clone(),
            width: decoded.width,
            height: decoded.height,
            srgb,
            pixels: decoded.pixels.clone(),
            generation: 1,
        });
        if let Some(pair) = tex_cache.get_mut(img_idx) {
            pair[srgb_slot] = Some(tid);
        }
        Some(tid)
    };

    // 5. Import materials including all 4 PBR maps, alphaMode, alphaCutoff, doubleSided,
    //    KHR_texture_transform, and KHR_materials_* extensions.
    let raw_materials = root_json.get("materials").and_then(|v| v.as_array());
    let mat_count = gltf_doc.materials().len();
    let mut mat_map: Vec<Option<MaterialId>> = vec![None; mat_count];
    let mut mat_uv_transforms: Vec<Option<GltfUvTransform>> = vec![None; mat_count];

    for mat in gltf_doc.materials() {
        let pbr = mat.pbr_metallic_roughness();
        let mut albedo_texture = pbr
            .base_color_texture()
            .and_then(|info| resolve_tex(scene, info.texture().source().index(), true));
        let normal_texture = mat
            .normal_texture()
            .and_then(|info| resolve_tex(scene, info.texture().source().index(), false));
        let mr_img_idx = pbr
            .metallic_roughness_texture()
            .map(|info| info.texture().source().index());
        let occ_info = mat.occlusion_texture();
        let mut mr_texture = match (mr_img_idx, occ_info) {
            (Some(mi), Some(oi))
                if mi == oi.texture().source().index()
                    && (oi.strength().clamp(0.0, 1.0) - 1.0).abs() < 1e-4 =>
            {
                resolve_tex(scene, mi, false)
            }
            (mi_opt, Some(oi)) => {
                let occ_idx = oi.texture().source().index();
                let strength = if oi.strength().is_finite() {
                    oi.strength().clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if let Some(occ_dec) = decoded_images.get(occ_idx).and_then(|o| o.as_ref()) {
                    let mr_dec = mi_opt.and_then(|mi| decoded_images.get(mi).and_then(|o| o.as_ref()));
                    let (w, h) = mr_dec
                        .map(|m| (m.width, m.height))
                        .unwrap_or((occ_dec.width, occ_dec.height));
                    let mut pixels = vec![255u8; (w as usize) * (h as usize) * 4];
                    let ow = occ_dec.width.max(1);
                    let oh = occ_dec.height.max(1);
                    for y in 0..h {
                        let oy = ((y as u64 * oh as u64) / h.max(1) as u64).min(oh as u64 - 1) as usize;
                        for x in 0..w {
                            let ox = ((x as u64 * ow as u64) / w.max(1) as u64).min(ow as u64 - 1) as usize;
                            let oi_px = (oy * ow as usize + ox) * 4;
                            let occ_r = occ_dec.pixels.get(oi_px).copied().unwrap_or(255) as f32;
                            let ao_u8 = (255.0 + strength * (occ_r - 255.0)).round().clamp(0.0, 255.0) as u8;
                            let dst = (y as usize * w as usize + x as usize) * 4;
                            if let Some(m) = mr_dec
                                && let Some(mp) = m.pixels.get(dst..dst + 4)
                            {
                                pixels[dst] = ao_u8;
                                pixels[dst + 1] = mp[1];
                                pixels[dst + 2] = mp[2];
                                pixels[dst + 3] = 255;
                            } else {
                                pixels[dst] = ao_u8;
                            }
                        }
                    }
                    Some(scene.add_texture(TextureData {
                        id: TextureId(0),
                        name: format!("{}_ORM", mat.name().unwrap_or("Mat")),
                        width: w,
                        height: h,
                        srgb: false,
                        pixels,
                        generation: 1,
                    }))
                } else {
                    mi_opt.and_then(|mi| resolve_tex(scene, mi, false))
                }
            }
            (Some(mi), None) => resolve_tex(scene, mi, false),
            (None, None) => None,
        };
        let emissive_texture = mat
            .emissive_texture()
            .and_then(|info| resolve_tex(scene, info.texture().source().index(), true));

        let emissive = mat.emissive_factor();
        let has_emissive_factor = emissive[0] > 0.0 || emissive[1] > 0.0 || emissive[2] > 0.0;
        let mut emissive_strength = if has_emissive_factor { 1.0 } else { 0.0 };
        let mut ior = 1.5f32;
        let mut transmission = 0.0f32;
        let mut clearcoat = 0.0f32;
        let mut clearcoat_roughness = 0.1f32;
        let normal_scale = mat
            .normal_texture()
            .map(|info| info.scale())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(1.0)
            .clamp(0.0, 10.0);
        let mut specular_factor = 1.0f32;
        let mut specular_color = [1.0f32; 3];
        let mut anisotropy = 0.0f32;
        let mut anisotropy_rotation = 0.0f32;
        let mut anisotropy_texture: Option<TextureId> = None;
        let mut iridescence = 0.0f32;
        let mut iridescence_ior = 1.3f32;
        let mut iridescence_thickness_nm = 400.0f32;
        let mut sheen = 0.0f32;
        let mut sheen_tint = [1.0f32; 3];
        let mut sheen_roughness = 0.5f32;
        let mut absorption_color = [1.0f32; 3];
        let mut absorption_distance = 100.0f32;
        let mut dispersion = 0.0f32;
        let mut unlit = false;
        let mut subsurface = 0.0f32;
        let mut subsurface_color = [1.0f32, 0.88, 0.78];
        let mut subsurface_radius = [1.0f32, 0.35, 0.18];
        let mut sg_override: Option<([f32; 4], f32, f32)> = None;
        let lin_to_srgb = |c: f32| -> f32 {
            let x = c.clamp(0.0, 1.0);
            if x <= 0.0031308 {
                x * 12.92
            } else {
                1.055 * x.powf(1.0 / 2.4) - 0.055
            }
        };

        // Parse KHR_materials_* and KHR_texture_transform from raw JSON
        if let Some(mat_idx) = mat.index()
            && let Some(raw_mat) = raw_materials.and_then(|arr| arr.get(mat_idx))
        {
            if let Some(uv_tf) = extract_material_uv_transform(raw_mat)
                && let Some(slot) = mat_uv_transforms.get_mut(mat_idx)
            {
                *slot = Some(uv_tf);
            }
            if let Some(exts) = raw_mat.get("extensions").and_then(|v| v.as_object()) {
                if exts.contains_key("KHR_materials_unlit") {
                    unlit = true;
                }
                if let Some(es) = exts.get("KHR_materials_emissive_strength").and_then(|v| v.as_object()).and_then(|o| json_f32(o, "emissiveStrength"))
                    && es >= 0.0
                {
                    emissive_strength = es;
                }
                if let Some(tf) = exts.get("KHR_materials_transmission").and_then(|v| v.as_object()).and_then(|o| json_f32(o, "transmissionFactor")) {
                    transmission = tf.clamp(0.0, 1.0);
                }
                if let Some(v_ior) = exts.get("KHR_materials_ior").and_then(|v| v.as_object()).and_then(|o| json_f32(o, "ior"))
                    && v_ior >= 1.0
                {
                    ior = v_ior.clamp(1.0, 4.0);
                }
                if let Some(cc_ext) = exts.get("KHR_materials_clearcoat").and_then(|v| v.as_object()) {
                    if let Some(cf) = json_f32(cc_ext, "clearcoatFactor") {
                        clearcoat = cf.clamp(0.0, 1.0);
                    }
                    clearcoat_roughness = json_f32(cc_ext, "clearcoatRoughnessFactor")
                        .map(|v| v.clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                }
                if let Some(aniso_ext) = exts.get("KHR_materials_anisotropy").and_then(|v| v.as_object()) {
                    if let Some(a) = json_f32(aniso_ext, "anisotropyStrength") {
                        anisotropy = a.clamp(0.0, 1.0);
                    }
                    if let Some(rot) = json_f32(aniso_ext, "anisotropyRotation") {
                        anisotropy_rotation = rot;
                    }
                    if let Some(src) = json_tex_src(aniso_ext, "anisotropyTexture", &gltf_doc) {
                        anisotropy_texture = resolve_tex(scene, src, false);
                    }
                }
                if let Some(irid_ext) = exts.get("KHR_materials_iridescence").and_then(|v| v.as_object()) {
                    if let Some(f) = json_f32(irid_ext, "iridescenceFactor") {
                        iridescence = f.clamp(0.0, 1.0);
                    }
                    if let Some(ii) = json_f32(irid_ext, "iridescenceIor") {
                        iridescence_ior = ii.clamp(1.0, 2.5);
                    }
                    let t_min = json_f32(irid_ext, "iridescenceThicknessMinimum").unwrap_or(100.0);
                    let t_max = json_f32(irid_ext, "iridescenceThicknessMaximum").unwrap_or(400.0);
                    iridescence_thickness_nm = if irid_ext.contains_key("iridescenceThicknessTexture") {
                        0.5 * (t_min + t_max)
                    } else {
                        t_max
                    }
                    .clamp(0.0, 1200.0);
                }
                if let Some(sheen_ext) = exts.get("KHR_materials_sheen").and_then(|v| v.as_object()) {
                    let mut sc = [0.0f32; 3];
                    if json_f32_arr(sheen_ext, "sheenColorFactor", &mut sc) {
                        let max_c = sc[0].max(sc[1]).max(sc[2]).clamp(0.0, 1.0);
                        if max_c > 1e-5 {
                            sheen = max_c;
                            sheen_tint = [
                                lin_to_srgb((sc[0] / max_c).clamp(0.0, 1.0)),
                                lin_to_srgb((sc[1] / max_c).clamp(0.0, 1.0)),
                                lin_to_srgb((sc[2] / max_c).clamp(0.0, 1.0)),
                            ];
                        }
                    }
                    sheen_roughness = json_f32(sheen_ext, "sheenRoughnessFactor")
                        .map(|v| v.clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                }
                if let Some(vol_ext) = exts.get("KHR_materials_volume").and_then(|v| v.as_object()) {
                    let mut ac = [1.0f32; 3];
                    if json_f32_arr(vol_ext, "attenuationColor", &mut ac) {
                        absorption_color = [lin_to_srgb(ac[0]), lin_to_srgb(ac[1]), lin_to_srgb(ac[2])];
                    }
                    if let Some(ad) = json_f32(vol_ext, "attenuationDistance")
                        && ad > 0.0
                    {
                        absorption_distance = ad.clamp(0.001, 1000.0);
                    }
                }
                if let Some(spec_ext) = exts.get("KHR_materials_specular").and_then(|v| v.as_object()) {
                    if let Some(sf) = json_f32(spec_ext, "specularFactor") {
                        specular_factor = sf.clamp(0.0, 1.0);
                    }
                    let mut sc = [1.0f32; 3];
                    if json_f32_arr(spec_ext, "specularColorFactor", &mut sc) {
                        specular_color = [lin_to_srgb(sc[0]), lin_to_srgb(sc[1]), lin_to_srgb(sc[2])];
                    }
                }
                if let Some(disp) = exts.get("KHR_materials_dispersion").and_then(|v| v.as_object()).and_then(|o| json_f32(o, "dispersion"))
                    && disp > 0.0
                {
                    dispersion = (((ior - 1.0).max(0.05) * disp) / 40.0).clamp(0.0, 0.20);
                }
                if let Some(sg_ext) = exts.get("KHR_materials_pbrSpecularGlossiness").and_then(|v| v.as_object()) {
                    let mut df = [1.0f32; 4];
                    json_f32_arr(sg_ext, "diffuseFactor", &mut df);
                    let mut sf = [1.0f32; 3];
                    json_f32_arr(sg_ext, "specularFactor", &mut sf);
                    let gf = json_f32(sg_ext, "glossinessFactor").unwrap_or(1.0).clamp(0.0, 1.0);
                    let diff_src = json_tex_src(sg_ext, "diffuseTexture", &gltf_doc);
                    let sg_src = json_tex_src(sg_ext, "specularGlossinessTexture", &gltf_doc);
                    let df = [df[0].clamp(0.0, 1.0), df[1].clamp(0.0, 1.0), df[2].clamp(0.0, 1.0), df[3].clamp(0.0, 1.0)];
                    let sf = [sf[0].clamp(0.0, 1.0), sf[1].clamp(0.0, 1.0), sf[2].clamp(0.0, 1.0)];

                    if let Some(sg_img_idx) = sg_src
                        && let Some(sg_dec) = decoded_images.get(sg_img_idx).and_then(|o| o.as_ref())
                    {
                        let diff_dec = diff_src.and_then(|di| decoded_images.get(di).and_then(|o| o.as_ref()));
                        let (alb_id, mr_id) = synthesize_spec_gloss_textures(
                            scene,
                            mat.name().unwrap_or("SpecGloss"),
                            sg_dec,
                            diff_dec,
                            df,
                            sf,
                            gf,
                        );
                        albedo_texture = Some(alb_id);
                        mr_texture = Some(mr_id);
                        sg_override = Some(([1.0, 1.0, 1.0, df[3]], 1.0, 1.0));
                    } else {
                        if let Some(di) = diff_src {
                            albedo_texture = resolve_tex(scene, di, true);
                        }
                        let (base_l, met, rough) = spec_gloss_to_metal_rough([df[0], df[1], df[2]], sf, gf);
                        sg_override = Some(([base_l[0], base_l[1], base_l[2], df[3]], met, rough));
                    }
                }
            }
            let sss_src = raw_mat
                .get("extensions")
                .and_then(|v| v.get("KHR_materials_subsurface"))
                .and_then(|v| v.as_object())
                .or_else(|| {
                    raw_mat
                        .get("extras")
                        .and_then(|e| e.get("bary").or(Some(e)))
                        .and_then(|v| v.as_object())
                });
            if let Some(so) = sss_src {
                if let Some(s) = json_f32(so, "subsurface").or_else(|| json_f32(so, "subsurfaceFactor")) {
                    subsurface = s.clamp(0.0, 1.0);
                }
                let mut sc = [0.0f32; 3];
                if json_f32_arr(so, "subsurfaceColor", &mut sc)
                    || json_f32_arr(so, "subsurface_color", &mut sc)
                {
                    subsurface_color = [
                        lin_to_srgb(sc[0].clamp(0.0, 1.0)),
                        lin_to_srgb(sc[1].clamp(0.0, 1.0)),
                        lin_to_srgb(sc[2].clamp(0.0, 1.0)),
                    ];
                }
                let mut sr = [0.0f32; 3];
                if json_f32_arr(so, "subsurfaceRadius", &mut sr)
                    || json_f32_arr(so, "subsurface_radius", &mut sr)
                {
                    subsurface_radius = [sr[0].max(0.0), sr[1].max(0.0), sr[2].max(0.0)];
                }
            }
        }

        let alpha_mode = match mat.alpha_mode() {
            gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
            gltf::material::AlphaMode::Mask => AlphaMode::Mask,
            gltf::material::AlphaMode::Blend => AlphaMode::Blend,
        };
        let alpha_cutoff = mat
            .alpha_cutoff()
            .filter(|v| v.is_finite())
            .unwrap_or(0.5)
            .clamp(0.0, 1.0);

        let (base_c, met_f, rough_f) = sg_override.unwrap_or_else(|| {
            (pbr.base_color_factor(), pbr.metallic_factor(), pbr.roughness_factor())
        });
        let sanitize_c = |v: f32, def: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { def };

        let pbr_mat = PbrMaterial {
            id: MaterialId(0),
            name: mat
                .name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("GltfMaterial_{}", mat.index().unwrap_or(0))),
            base_color: [
                lin_to_srgb(sanitize_c(base_c[0], 1.0)),
                lin_to_srgb(sanitize_c(base_c[1], 1.0)),
                lin_to_srgb(sanitize_c(base_c[2], 1.0)),
                sanitize_c(base_c[3], 1.0),
            ],
            metallic: sanitize_c(met_f, 0.0),
            roughness: sanitize_c(rough_f, 0.5),
            emissive: [
                lin_to_srgb(sanitize_c(emissive[0], 0.0)),
                lin_to_srgb(sanitize_c(emissive[1], 0.0)),
                lin_to_srgb(sanitize_c(emissive[2], 0.0)),
            ],
            emissive_strength,
            ior,
            transmission,
            clearcoat,
            clearcoat_roughness,
            alpha_mode,
            alpha_cutoff,
            double_sided: mat.double_sided(),
            albedo_texture,
            normal_texture,
            metallic_roughness_texture: mr_texture,
            emissive_texture,
            shader_graph: None,
            anisotropy,
            anisotropy_rotation,
            anisotropy_texture,
            iridescence,
            iridescence_ior,
            iridescence_thickness_nm,
            sheen,
            sheen_tint,
            sheen_roughness,
            absorption_color,
            absorption_distance,
            normal_scale,
            specular_factor,
            specular_color,
            dispersion,
            unlit,
            subsurface,
            subsurface_color,
            subsurface_radius,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        };
        let mid = scene.add_material(pbr_mat);
        if let Some(idx) = mat.index()
            && let Some(slot) = mat_map.get_mut(idx)
        {
            *slot = Some(mid);
        }
    }

    let default_mat = scene.materials.keys().next().copied();
    let mut created = Vec::new();

    // Evaluate glTF keyframe animation (explicit `anim_time`, `BARY_GLTF_ANIM_TIME`, or default t=0.0)
    // and compute per-node local/world matrices for exact skeletal skinning & animated hierarchies!
    let anim_time = anim_time_override
        .filter(|t| t.is_finite() && *t >= 0.0)
        .or_else(|| {
            std::env::var("BARY_GLTF_ANIM_TIME")
                .ok()
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|t| t.is_finite() && *t >= 0.0)
        })
        .unwrap_or(0.0);
    let (node_local_mats, node_world_mats, node_morph_weights) =
        evaluate_gltf_pose(&gltf_doc, &buffers, anim_time);
    let mut visited_nodes = vec![false; node_local_mats.len()];

    // Mesh cache keyed by `(gltf_mesh_idx, prim_idx, uv_transform_bits, neg_bake, skin_node_key)`
    let mut imported_mesh_cache: Vec<(MeshCacheKey, MeshId)> = Vec::new();

    let raw_nodes = root_json.get("nodes").and_then(|v| v.as_array());
    let raw_punctual_lights = root_json
        .get("extensions")
        .and_then(|e| e.get("KHR_lights_punctual"))
        .and_then(|k| k.get("lights"))
        .and_then(|v| v.as_array());
    let mut imported_light_nodes = vec![false; node_local_mats.len()];

    // Per glTF 2.0 §3.5 ("Scenes"), load ONLY `default_scene` (falling back to scene 0) so
    // multi-scene Blender exports never merge hidden/asset scenes or duplicate every mesh N times!
    if let Some(gltf_scene) = gltf_doc.default_scene().or_else(|| gltf_doc.scenes().next()) {
        for node in gltf_scene.nodes() {
            import_node(
                scene,
                &gltf_doc,
                &node,
                None,
                Mat4::IDENTITY,
                &buffers,
                &node_local_mats,
                &node_world_mats,
                &node_morph_weights,
                raw_nodes,
                raw_punctual_lights,
                &mut imported_light_nodes,
                &mat_map,
                &mat_uv_transforms,
                default_mat,
                &mut imported_mesh_cache,
                &mut visited_nodes,
                &mut created,
            )?;
        }
    }

    scene.bump_version();
    Ok(created)
}

fn parse_uv_transform_from_tex_info(tex_info: &Value) -> Option<GltfUvTransform> {
    let base_tc = tex_info
        .get("texCoord")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let ext = tex_info
        .get("extensions")
        .and_then(|e| e.get("KHR_texture_transform"))
        .and_then(|v| v.as_object());

    if let Some(khr) = ext {
        let mut tf = GltfUvTransform {
            tex_coord: base_tc,
            ..Default::default()
        };
        if let Some(arr) = khr.get("offset").and_then(|v| v.as_array())
            && arr.len() >= 2
            && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64())
            && x.is_finite()
            && y.is_finite()
        {
            tf.offset = [x as f32, y as f32];
        }
        if let Some(arr) = khr.get("scale").and_then(|v| v.as_array())
            && arr.len() >= 2
            && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64())
            && x.is_finite()
            && y.is_finite()
        {
            tf.scale = [x as f32, y as f32];
        }
        if let Some(rot) = khr.get("rotation").and_then(|v| v.as_f64())
            && rot.is_finite()
        {
            tf.rotation = rot as f32;
        }
        if let Some(tc) = khr.get("texCoord").and_then(|v| v.as_u64()) {
            tf.tex_coord = tc as u32;
        }
        return Some(tf);
    }

    if base_tc != 0 {
        return Some(GltfUvTransform {
            tex_coord: base_tc,
            ..Default::default()
        });
    }
    None
}

#[inline(never)]
fn json_f32(obj: &serde_json::Map<String, Value>, key: &str) -> Option<f32> {
    obj.get(key)
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
}

#[inline(never)]
fn json_f32_arr(obj: &serde_json::Map<String, Value>, key: &str, dst: &mut [f32]) -> bool {
    let Some(arr) = obj.get(key).and_then(|v| v.as_array()) else {
        return false;
    };
    if arr.len() < dst.len() {
        return false;
    }
    let mut tmp = [0.0f32; 4];
    for i in 0..dst.len() {
        let Some(v) = arr[i].as_f64().filter(|v| v.is_finite()) else {
            return false;
        };
        tmp[i] = v as f32;
    }
    dst.copy_from_slice(&tmp[..dst.len()]);
    true
}

#[inline(never)]
fn json_tex_src(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    gltf_doc: &gltf::Document,
) -> Option<usize> {
    let ti = obj.get(key)?.get("index")?.as_u64()? as usize;
    gltf_doc.textures().nth(ti).map(|t| t.source().index())
}

#[inline(never)]
fn synthesize_spec_gloss_textures(
    scene: &mut Scene,
    mname: &str,
    sg_dec: &DecodedImage,
    diff_dec: Option<&DecodedImage>,
    df: [f32; 4],
    sf: [f32; 3],
    gf: f32,
) -> (TextureId, TextureId) {
    let srgb_to_lin = |u: u8| -> f32 {
        let x = f32::from(u) / 255.0;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    };
    let lin_to_srgb_u8 = |c: f32| -> u8 {
        let x = c.clamp(0.0, 1.0);
        let s = if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round().clamp(0.0, 255.0) as u8
    };
    let (sw, sh) = (sg_dec.width.max(1), sg_dec.height.max(1));
    let (w, h) = diff_dec.map(|d| (d.width.max(sw), d.height.max(sh))).unwrap_or((sw, sh));
    let total = (w as usize) * (h as usize);
    let mut alb_px = Vec::with_capacity(total * 4);
    let mut mr_px = Vec::with_capacity(total * 4);
    for py in 0..h {
        let sy = ((py as u64 * sh as u64) / h as u64).min(sh as u64 - 1) as usize;
        for px in 0..w {
            let sx = ((px as u64 * sw as u64) / w as u64).min(sw as u64 - 1) as usize;
            let si = (sy * sw as usize + sx) * 4;
            let spec_l = [
                srgb_to_lin(sg_dec.pixels[si]) * sf[0],
                srgb_to_lin(sg_dec.pixels[si + 1]) * sf[1],
                srgb_to_lin(sg_dec.pixels[si + 2]) * sf[2],
            ];
            let gloss = (f32::from(sg_dec.pixels[si + 3]) / 255.0) * gf;
            let (diff_l, alpha) = if let Some(d) = diff_dec {
                let (dw, dh) = (d.width.max(1), d.height.max(1));
                let dx = ((px as u64 * dw as u64) / w as u64).min(dw as u64 - 1) as usize;
                let dy = ((py as u64 * dh as u64) / h as u64).min(dh as u64 - 1) as usize;
                let di = (dy * dw as usize + dx) * 4;
                (
                    [
                        srgb_to_lin(d.pixels[di]) * df[0],
                        srgb_to_lin(d.pixels[di + 1]) * df[1],
                        srgb_to_lin(d.pixels[di + 2]) * df[2],
                    ],
                    (f32::from(d.pixels[di + 3]) / 255.0) * df[3],
                )
            } else {
                ([df[0], df[1], df[2]], df[3])
            };
            let (base_l, met, rough) = spec_gloss_to_metal_rough(diff_l, spec_l, gloss);
            alb_px.extend_from_slice(&[
                lin_to_srgb_u8(base_l[0]),
                lin_to_srgb_u8(base_l[1]),
                lin_to_srgb_u8(base_l[2]),
                (alpha * 255.0).round().clamp(0.0, 255.0) as u8,
            ]);
            mr_px.extend_from_slice(&[
                255,
                (rough * 255.0).round().clamp(0.0, 255.0) as u8,
                (met * 255.0).round().clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    }
    let alb_id = scene.add_texture(TextureData {
        id: TextureId(0),
        name: format!("{mname}_SG_Albedo"),
        width: w,
        height: h,
        srgb: true,
        pixels: alb_px,
        generation: 1,
    });
    let mr_id = scene.add_texture(TextureData {
        id: TextureId(0),
        name: format!("{mname}_SG_MR"),
        width: w,
        height: h,
        srgb: false,
        pixels: mr_px,
        generation: 1,
    });
    (alb_id, mr_id)
}

/// Official Khronos `KHR_materials_pbrSpecularGlossiness` -> Metallic-Roughness PBR conversion.
fn spec_gloss_to_metal_rough(diff: [f32; 3], spec: [f32; 3], gloss: f32) -> ([f32; 3], f32, f32) {
    const F0: f32 = 0.04;
    let perceived = |c: [f32; 3]| (0.299 * c[0] * c[0] + 0.587 * c[1] * c[1] + 0.114 * c[2] * c[2]).sqrt();
    let one_minus_spec = (1.0 - spec[0].max(spec[1]).max(spec[2])).clamp(0.0, 1.0);
    let diff_p = perceived(diff);
    let spec_p = perceived(spec);
    let metallic = if spec_p < F0 {
        0.0
    } else {
        let b = diff_p * one_minus_spec / (1.0 - F0) + spec_p - 2.0 * F0;
        let c = F0 - spec_p;
        let disc = (b * b - 4.0 * F0 * c).max(0.0);
        ((-b + disc.sqrt()) / (2.0 * F0)).clamp(0.0, 1.0)
    };
    let inv_om = 1.0 / (1.0 - metallic).max(1e-6);
    let inv_m = 1.0 / metallic.max(1e-6);
    let m2 = metallic * metallic;
    let mut base = [0.0f32; 3];
    for i in 0..3 {
        let from_diff = diff[i] * (one_minus_spec / (1.0 - F0)) * inv_om;
        let from_spec = (spec[i] - F0 * (1.0 - metallic)) * inv_m;
        base[i] = (from_diff * (1.0 - m2) + from_spec * m2).clamp(0.0, 1.0);
    }
    (base, metallic, (1.0 - gloss).clamp(0.04, 1.0))
}

fn extract_material_uv_transform(raw_mat: &Value) -> Option<GltfUvTransform> {
    let pbr = raw_mat.get("pbrMetallicRoughness");
    let sg = raw_mat
        .get("extensions")
        .and_then(|e| e.get("KHR_materials_pbrSpecularGlossiness"));
    let candidates = [
        pbr.and_then(|p| p.get("baseColorTexture")),
        sg.and_then(|s| s.get("diffuseTexture")),
        sg.and_then(|s| s.get("specularGlossinessTexture")),
        raw_mat.get("normalTexture"),
        pbr.and_then(|p| p.get("metallicRoughnessTexture")),
        raw_mat.get("emissiveTexture"),
    ];
    for info in candidates.into_iter().flatten() {
        if let Some(tf) = parse_uv_transform_from_tex_info(info) {
            return Some(tf);
        }
    }
    None
}

/// Strip invalid negative `texCoord` integers (e.g. Blender 5.x exporting `"texCoord": -1`
/// on UV-less textured materials) so the strict `gltf` crate parser never fails on real exports.
fn sanitize_negative_gltf_indices(val: &mut Value) -> bool {
    let mut changed = false;
    match val {
        Value::Object(map) => {
            if let Some(tc) = map.get("texCoord").and_then(|v| v.as_i64())
                && tc < 0
            {
                map.remove("texCoord");
                changed = true;
            }
            for v in map.values_mut() {
                if sanitize_negative_gltf_indices(v) {
                    changed = true;
                }
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                if sanitize_negative_gltf_indices(v) {
                    changed = true;
                }
            }
        }
        _ => {}
    }
    changed
}

fn rebuild_sanitized_gltf_bytes(orig: &[u8], sanitized_json: &Value) -> Result<Vec<u8>, IoError> {
    let mut json_bytes = serde_json::to_vec(sanitized_json)?;
    if orig.len() >= 20 && u32::from_le_bytes([orig[0], orig[1], orig[2], orig[3]]) == GLB_MAGIC {
        let orig_jlen = u32::from_le_bytes([orig[12], orig[13], orig[14], orig[15]]) as usize;
        let bin_tail = orig.get(20 + orig_jlen..).unwrap_or(&[]);
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let total = 20 + json_bytes.len() + bin_tail.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(bin_tail);
        Ok(out)
    } else {
        Ok(json_bytes)
    }
}

#[inline(never)]
fn gltf_err(msg: &str) -> IoError {
    IoError::Gltf(msg.to_owned())
}

#[inline(never)]
fn gltf_err_d(prefix: &str, detail: &dyn std::fmt::Display) -> IoError {
    IoError::Gltf(format!("{prefix}: {detail}"))
}

fn prevalidate_and_extract_json(bytes: &[u8]) -> Result<Value, IoError> {
    if bytes.len() >= 4 && u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == GLB_MAGIC
    {
        if bytes.len() < 20 {
            return Err(gltf_err("truncated GLB header"));
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version != 2 {
            return Err(gltf_err_d("unsupported GLB version", &version));
        }
        let total_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if total_len < 20 || total_len > bytes.len() {
            return Err(gltf_err_d("invalid GLB declared length", &total_len));
        }
        let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        let json_type = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        if json_type != CHUNK_JSON {
            return Err(gltf_err("first GLB chunk is not JSON"));
        }
        let json_end = 20usize
            .checked_add(json_len)
            .ok_or_else(|| gltf_err("GLB JSON chunk length overflow"))?;
        if json_end > total_len {
            return Err(gltf_err("GLB JSON chunk exceeds container length"));
        }
        // Validate optional BIN chunk framing if present
        if json_end < total_len {
            if json_end + 8 > total_len {
                return Err(gltf_err("truncated GLB BIN chunk header"));
            }
            let bin_len = u32::from_le_bytes([
                bytes[json_end],
                bytes[json_end + 1],
                bytes[json_end + 2],
                bytes[json_end + 3],
            ]) as usize;
            let bin_type = u32::from_le_bytes([
                bytes[json_end + 4],
                bytes[json_end + 5],
                bytes[json_end + 6],
                bytes[json_end + 7],
            ]);
            if bin_type != CHUNK_BIN {
                return Err(gltf_err("second GLB chunk is not BIN"));
            }
            let bin_end = (json_end + 8)
                .checked_add(bin_len)
                .ok_or_else(|| gltf_err("GLB BIN chunk length overflow"))?;
            if bin_end > total_len {
                return Err(gltf_err("GLB BIN chunk exceeds container length"));
            }
        }
        serde_json::from_slice(&bytes[20..json_end]).map_err(|e| gltf_err_d("invalid GLB JSON chunk", &e))
    } else {
        let root: Value = serde_json::from_slice(bytes)
            .map_err(|e| gltf_err_d("invalid glTF JSON", &e))?;
        if !root.is_object() {
            return Err(gltf_err("glTF root must be a JSON object"));
        }
        Ok(root)
    }
}

fn prevalidate_json_limits(root: &Value) -> Result<(), IoError> {
    if let Some(buffers) = root.get("buffers").and_then(|v| v.as_array()) {
        for b in buffers {
            let blen = b.get("byteLength").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if blen > MAX_BUFFER_BYTES {
                return Err(gltf_err_d("buffer byteLength exceeds safety limit", &blen));
            }
        }
    }
    if let Some(accessors) = root.get("accessors").and_then(|v| v.as_array()) {
        for a in accessors {
            let count = a.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if count > MAX_ACCESSOR_ELEMENTS {
                return Err(gltf_err_d("accessor count exceeds safety limit", &count));
            }
            if let Some(sparse) = a.get("sparse") {
                let scount = sparse.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if scount > count {
                    return Err(gltf_err_d("accessor sparse.count exceeds accessor.count", &scount));
                }
            }
        }
    }
    Ok(())
}

fn load_buffers(gltf_doc: &gltf::Gltf, base_dir: Option<&Path>) -> Result<Vec<Vec<u8>>, IoError> {
    let mut buffers = Vec::new();
    for buf in gltf_doc.buffers() {
        let data = match buf.source() {
            gltf::buffer::Source::Bin => gltf_doc
                .blob
                .clone()
                .ok_or_else(|| gltf_err("GLB missing BIN chunk for buffer 0"))?,
            gltf::buffer::Source::Uri(uri) => {
                if let Some(b64) = extract_base64_data_uri(uri) {
                    base64::engine::general_purpose::STANDARD
                        .decode(b64)
                        .map_err(|e| gltf_err_d("invalid base64 buffer URI", &e))?
                } else if let Some(dir) = base_dir {
                    if uri.contains("..") || Path::new(uri).is_absolute() {
                        return Err(gltf_err_d("unsafe buffer URI", &uri));
                    }
                    std::fs::read(dir.join(uri))
                        .map_err(|e| gltf_err_d("failed reading buffer", &e))?
                } else {
                    return Err(gltf_err_d("external buffer URI unresolved", &uri));
                }
            }
        };
        if data.len() > MAX_BUFFER_BYTES {
            return Err(gltf_err("decoded buffer exceeds safety limit"));
        }
        buffers.push(data);
    }
    Ok(buffers)
}

fn extract_base64_data_uri(uri: &str) -> Option<&str> {
    if !uri.starts_with("data:") {
        return None;
    }
    let (meta, payload) = uri.split_once(',')?;
    meta.ends_with(";base64").then_some(payload)
}

fn load_image_safe(
    img: &gltf::Image,
    buffers: &[Vec<u8>],
    base_dir: Option<&Path>,
) -> Result<DecodedImage, IoError> {
    let raw_bytes: Vec<u8> = match img.source() {
        gltf::image::Source::View { view, .. } => {
            let buf = buffers
                .get(view.buffer().index())
                .ok_or_else(|| gltf_err("image buffer index out of bounds"))?;
            let start = view.offset();
            let end = start
                .checked_add(view.length())
                .ok_or_else(|| gltf_err("image bufferView offset overflow"))?;
            if end > buf.len() {
                return Err(gltf_err("image bufferView out of bounds"));
            }
            buf[start..end].to_vec()
        }
        gltf::image::Source::Uri { uri, .. } => {
            if let Some(b64) = extract_base64_data_uri(uri) {
                base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .map_err(|e| gltf_err_d("bad image base64", &e))?
            } else if let Some(dir) = base_dir {
                if uri.contains("..") || Path::new(uri).is_absolute() {
                    return Err(gltf_err_d("unsafe image URI", &uri));
                }
                std::fs::read(dir.join(uri))
                    .map_err(|e| gltf_err_d("image read error", &e))?
            } else {
                return Err(gltf_err("external image URI unavailable"));
            }
        }
    };

    let dyn_img = image::load_from_memory(&raw_bytes)
        .map_err(|e| gltf_err_d("image decode failed", &e))?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err(gltf_err("invalid image dimensions"));
    }
    Ok(DecodedImage {
        name: img
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("GltfTexture_{}", img.index())),
        width: w,
        height: h,
        pixels: rgba.into_raw(),
    })
}

// ============================================================================
// Bounds-Checked Accessor & `accessor.sparse` Reader (With or Without BufferView)
// ============================================================================

fn component_size(dt: gltf::accessor::DataType) -> usize {
    match dt {
        gltf::accessor::DataType::I8 | gltf::accessor::DataType::U8 => 1,
        gltf::accessor::DataType::I16 | gltf::accessor::DataType::U16 => 2,
        gltf::accessor::DataType::U32 | gltf::accessor::DataType::F32 => 4,
    }
}

fn read_scalar_f32(
    slice: &[u8],
    dt: gltf::accessor::DataType,
    normalized: bool,
) -> Result<f32, IoError> {
    let v = match dt {
        gltf::accessor::DataType::F32 => {
            if slice.len() < 4 {
                return Err(IoError::Gltf("truncated F32 element".into()));
            }
            f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
        }
        gltf::accessor::DataType::U8 => {
            let raw = slice[0] as f32;
            if normalized { raw / 255.0 } else { raw }
        }
        gltf::accessor::DataType::I8 => {
            let raw = (slice[0] as i8) as f32;
            if normalized {
                (raw / 127.0).max(-1.0)
            } else {
                raw
            }
        }
        gltf::accessor::DataType::U16 => {
            if slice.len() < 2 {
                return Err(IoError::Gltf("truncated U16 element".into()));
            }
            let raw = u16::from_le_bytes([slice[0], slice[1]]) as f32;
            if normalized { raw / 65535.0 } else { raw }
        }
        gltf::accessor::DataType::I16 => {
            if slice.len() < 2 {
                return Err(IoError::Gltf("truncated I16 element".into()));
            }
            let raw = i16::from_le_bytes([slice[0], slice[1]]) as f32;
            if normalized {
                (raw / 32767.0).max(-1.0)
            } else {
                raw
            }
        }
        gltf::accessor::DataType::U32 => {
            if slice.len() < 4 {
                return Err(IoError::Gltf("truncated U32 element".into()));
            }
            u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as f32
        }
    };
    Ok(if v.is_finite() { v } else { 0.0 })
}

fn read_scalar_u32(slice: &[u8], dt: gltf::accessor::DataType) -> Result<u32, IoError> {
    match dt {
        gltf::accessor::DataType::U8 => Ok(slice[0] as u32),
        gltf::accessor::DataType::U16 => {
            if slice.len() < 2 {
                return Err(IoError::Gltf("truncated U16 index".into()));
            }
            Ok(u16::from_le_bytes([slice[0], slice[1]]) as u32)
        }
        gltf::accessor::DataType::U32 => {
            if slice.len() < 4 {
                return Err(IoError::Gltf("truncated U32 index".into()));
            }
            Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
        }
        _ => Err(IoError::Gltf(format!("invalid index componentType {dt:?}"))),
    }
}

fn read_sparse_index_u32(
    slice: &[u8],
    it: gltf::accessor::sparse::IndexType,
) -> Result<usize, IoError> {
    match it {
        gltf::accessor::sparse::IndexType::U8 => Ok(slice[0] as usize),
        gltf::accessor::sparse::IndexType::U16 => {
            if slice.len() < 2 {
                return Err(IoError::Gltf("truncated sparse U16 index".into()));
            }
            Ok(u16::from_le_bytes([slice[0], slice[1]]) as usize)
        }
        gltf::accessor::sparse::IndexType::U32 => {
            if slice.len() < 4 {
                return Err(IoError::Gltf("truncated sparse U32 index".into()));
            }
            Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize)
        }
    }
}

fn sparse_index_size(it: gltf::accessor::sparse::IndexType) -> usize {
    match it {
        gltf::accessor::sparse::IndexType::U8 => 1,
        gltf::accessor::sparse::IndexType::U16 => 2,
        gltf::accessor::sparse::IndexType::U32 => 4,
    }
}

fn checked_view_slice<'a>(
    buffers: &'a [Vec<u8>],
    view: &gltf::buffer::View,
    extra_offset: usize,
    count: usize,
    elem_size: usize,
    stride: usize,
) -> Result<&'a [u8], IoError> {
    if stride < elem_size {
        return Err(IoError::Gltf(format!(
            "bufferView byteStride ({stride}) < element size ({elem_size})"
        )));
    }
    let buf = buffers
        .get(view.buffer().index())
        .ok_or_else(|| IoError::Gltf("bufferView buffer index out of bounds".into()))?;
    let view_start = view.offset();
    let view_end = view_start
        .checked_add(view.length())
        .ok_or_else(|| IoError::Gltf("bufferView end overflow".into()))?;
    if view_end > buf.len() {
        return Err(IoError::Gltf("bufferView exceeds buffer length".into()));
    }
    let start = view_start
        .checked_add(extra_offset)
        .ok_or_else(|| IoError::Gltf("accessor byteOffset overflow".into()))?;
    if count == 0 {
        if start > view_end {
            return Err(IoError::Gltf("accessor offset past bufferView end".into()));
        }
        return Ok(&buf[start..start]);
    }
    let span = (count - 1)
        .checked_mul(stride)
        .and_then(|s| s.checked_add(elem_size))
        .ok_or_else(|| IoError::Gltf("accessor byte span overflow".into()))?;
    let end = start
        .checked_add(span)
        .ok_or_else(|| IoError::Gltf("accessor end offset overflow".into()))?;
    if end > view_end {
        return Err(IoError::Gltf(format!(
            "accessor range [{start}..{end}] exceeds bufferView end {view_end}"
        )));
    }
    Ok(&buf[start..end])
}

fn read_accessor_vecn<const N: usize>(
    accessor: &gltf::Accessor,
    buffers: &[Vec<u8>],
    expected_dims: gltf::accessor::Dimensions,
) -> Result<Vec<[f32; N]>, IoError> {
    if accessor.dimensions() != expected_dims {
        return Err(IoError::Gltf(format!(
            "accessor dimension mismatch: expected {expected_dims:?}, got {:?}",
            accessor.dimensions()
        )));
    }
    let count = accessor.count();
    if count > MAX_ACCESSOR_ELEMENTS {
        return Err(IoError::Gltf("accessor count exceeds safety limit".into()));
    }
    let dt = accessor.data_type();
    let comp_sz = component_size(dt);
    let elem_sz = comp_sz * N;
    let normalized = accessor.normalized();

    // 1. Base bufferView OR zero-initialized base (glTF 2.0 §3.6.2.3)
    let mut out = vec![[0.0f32; N]; count];
    if let Some(view) = accessor.view() {
        let stride = view.stride().unwrap_or(elem_sz);
        let bytes = checked_view_slice(buffers, &view, accessor.offset(), count, elem_sz, stride)?;
        for (i, dst) in out.iter_mut().enumerate() {
            let base = i * stride;
            for (c, slot) in dst.iter_mut().enumerate() {
                *slot = read_scalar_f32(&bytes[base + c * comp_sz..], dt, normalized)?;
            }
        }
    }

    // 2. Apply `accessor.sparse` patches with strict bounds checking
    if let Some(sparse) = accessor.sparse() {
        let scount = sparse.count();
        if scount > count {
            return Err(IoError::Gltf("sparse.count exceeds accessor.count".into()));
        }
        let idx_info = sparse.indices();
        let idx_sz = sparse_index_size(idx_info.index_type());
        let idx_bytes = checked_view_slice(
            buffers,
            &idx_info.view(),
            idx_info.offset(),
            scount,
            idx_sz,
            idx_sz,
        )?;

        let val_info = sparse.values();
        let val_bytes = checked_view_slice(
            buffers,
            &val_info.view(),
            val_info.offset(),
            scount,
            elem_sz,
            elem_sz,
        )?;

        for k in 0..scount {
            let target_idx = read_sparse_index_u32(&idx_bytes[k * idx_sz..], idx_info.index_type())?;
            if target_idx >= count {
                return Err(IoError::Gltf(format!(
                    "sparse index {target_idx} out of bounds for accessor count {count}"
                )));
            }
            let base = k * elem_sz;
            for c in 0..N {
                out[target_idx][c] =
                    read_scalar_f32(&val_bytes[base + c * comp_sz..], dt, normalized)?;
            }
        }
    }

    Ok(out)
}

fn read_accessor_indices_u32(
    accessor: &gltf::Accessor,
    buffers: &[Vec<u8>],
) -> Result<Vec<u32>, IoError> {
    if accessor.dimensions() != gltf::accessor::Dimensions::Scalar {
        return Err(IoError::Gltf("index accessor must be SCALAR".into()));
    }
    let count = accessor.count();
    if count > MAX_ACCESSOR_ELEMENTS {
        return Err(IoError::Gltf("index accessor count exceeds safety limit".into()));
    }
    let dt = accessor.data_type();
    let elem_sz = component_size(dt);

    let mut out = vec![0u32; count];
    if let Some(view) = accessor.view() {
        let stride = view.stride().unwrap_or(elem_sz);
        let bytes = checked_view_slice(buffers, &view, accessor.offset(), count, elem_sz, stride)?;
        for (i, dst) in out.iter_mut().enumerate() {
            *dst = read_scalar_u32(&bytes[i * stride..], dt)?;
        }
    }

    if let Some(sparse) = accessor.sparse() {
        let scount = sparse.count();
        if scount > count {
            return Err(IoError::Gltf("sparse index count exceeds accessor.count".into()));
        }
        let idx_info = sparse.indices();
        let idx_sz = sparse_index_size(idx_info.index_type());
        let idx_bytes = checked_view_slice(
            buffers,
            &idx_info.view(),
            idx_info.offset(),
            scount,
            idx_sz,
            idx_sz,
        )?;
        let val_info = sparse.values();
        let val_bytes = checked_view_slice(
            buffers,
            &val_info.view(),
            val_info.offset(),
            scount,
            elem_sz,
            elem_sz,
        )?;
        for k in 0..scount {
            let target_idx = read_sparse_index_u32(&idx_bytes[k * idx_sz..], idx_info.index_type())?;
            if target_idx >= count {
                return Err(IoError::Gltf("sparse index out of bounds".into()));
            }
            out[target_idx] = read_scalar_u32(&val_bytes[k * elem_sz..], dt)?;
        }
    }

    Ok(out)
}

/// Expand triangle list / strip / fan indices into a flat triangle-list index stream.
fn expand_primitive_triangles(mode: gltf::mesh::Mode, raw_indices: &[u32]) -> Option<Vec<u32>> {
    match mode {
        gltf::mesh::Mode::Triangles => Some(raw_indices.to_vec()),
        gltf::mesh::Mode::TriangleStrip => {
            if raw_indices.len() < 3 {
                return Some(Vec::new());
            }
            let mut out = Vec::with_capacity((raw_indices.len() - 2) * 3);
            for i in 0..(raw_indices.len() - 2) {
                let (a, b, c) = (raw_indices[i], raw_indices[i + 1], raw_indices[i + 2]);
                if i.is_multiple_of(2) {
                    out.extend_from_slice(&[a, b, c]);
                } else {
                    out.extend_from_slice(&[b, a, c]);
                }
            }
            Some(out)
        }
        gltf::mesh::Mode::TriangleFan => {
            if raw_indices.len() < 3 {
                return Some(Vec::new());
            }
            let mut out = Vec::with_capacity((raw_indices.len() - 2) * 3);
            let root = raw_indices[0];
            for i in 1..(raw_indices.len() - 1) {
                out.extend_from_slice(&[root, raw_indices[i], raw_indices[i + 1]]);
            }
            Some(out)
        }
        // Points / Lines / LineLoop / LineStrip are non-surface primitives: skip cleanly
        _ => None,
    }
}

/// Filter out-of-bounds indices, duplicate vertex indices, non-finite coordinates,
/// and collinear zero-area degenerate triangles cleanly in f64 precision.
fn filter_valid_triangles(positions: &[[f32; 3]], tri_indices: &[u32]) -> Vec<u32> {
    let v_count = positions.len() as u32;
    let mut safe = Vec::with_capacity(tri_indices.len());
    for t in tri_indices.chunks_exact(3) {
        let (a, b, c) = (t[0], t[1], t[2]);
        if a >= v_count || b >= v_count || c >= v_count || a == b || b == c || c == a {
            continue;
        }
        let p0 = positions[a as usize];
        let p1 = positions[b as usize];
        let p2 = positions[c as usize];
        if !p0.iter().all(|v| v.is_finite())
            || !p1.iter().all(|v| v.is_finite())
            || !p2.iter().all(|v| v.is_finite())
        {
            continue;
        }
        let e1 = [
            p1[0] as f64 - p0[0] as f64,
            p1[1] as f64 - p0[1] as f64,
            p1[2] as f64 - p0[2] as f64,
        ];
        let e2 = [
            p2[0] as f64 - p0[0] as f64,
            p2[1] as f64 - p0[1] as f64,
            p2[2] as f64 - p0[2] as f64,
        ];
        let cx = e1[1] * e2[2] - e1[2] * e2[1];
        let cy = e1[2] * e2[0] - e1[0] * e2[2];
        let cz = e1[0] * e2[1] - e1[1] * e2[0];
        let cross_sq = cx * cx + cy * cy + cz * cz;
        if !cross_sq.is_finite() || cross_sq <= 1e-24 {
            continue;
        }
        safe.extend_from_slice(&[a, b, c]);
    }
    safe
}

fn read_accessor_scalars_f32(
    accessor: &gltf::Accessor,
    buffers: &[Vec<u8>],
) -> Result<Vec<f32>, IoError> {
    let vals = read_accessor_vecn::<1>(accessor, buffers, gltf::accessor::Dimensions::Scalar)?;
    Ok(vals.into_iter().map(|v| v[0]).collect())
}

fn read_accessor_vec4_u32(
    accessor: &gltf::Accessor,
    buffers: &[Vec<u8>],
) -> Result<Vec<[u32; 4]>, IoError> {
    if accessor.dimensions() != gltf::accessor::Dimensions::Vec4 {
        return Err(IoError::Gltf("JOINTS accessor must be VEC4".into()));
    }
    let count = accessor.count();
    if count > MAX_ACCESSOR_ELEMENTS {
        return Err(IoError::Gltf("JOINTS accessor exceeds safety limit".into()));
    }
    let dt = accessor.data_type();
    let comp_sz = component_size(dt);
    let elem_sz = comp_sz * 4;
    let mut out = vec![[0u32; 4]; count];
    if let Some(view) = accessor.view() {
        let stride = view.stride().unwrap_or(elem_sz);
        let bytes = checked_view_slice(buffers, &view, accessor.offset(), count, elem_sz, stride)?;
        for (i, dst) in out.iter_mut().enumerate() {
            let base = i * stride;
            for (c, slot) in dst.iter_mut().enumerate() {
                *slot = read_scalar_u32(&bytes[base + c * comp_sz..], dt)?;
            }
        }
    }
    Ok(out)
}

fn read_accessor_mat4(
    accessor: &gltf::Accessor,
    buffers: &[Vec<u8>],
) -> Result<Vec<Mat4>, IoError> {
    if accessor.dimensions() != gltf::accessor::Dimensions::Mat4 {
        return Err(IoError::Gltf("inverseBindMatrices accessor must be MAT4".into()));
    }
    let count = accessor.count();
    if count > MAX_ACCESSOR_ELEMENTS {
        return Err(IoError::Gltf("MAT4 accessor exceeds safety limit".into()));
    }
    let dt = accessor.data_type();
    let comp_sz = component_size(dt);
    let elem_sz = comp_sz * 16;
    let mut out = vec![Mat4::IDENTITY; count];
    if let Some(view) = accessor.view() {
        let stride = view.stride().unwrap_or(elem_sz);
        let bytes = checked_view_slice(buffers, &view, accessor.offset(), count, elem_sz, stride)?;
        for (i, dst) in out.iter_mut().enumerate() {
            let base = i * stride;
            let mut cols = [0.0f32; 16];
            for (c, slot) in cols.iter_mut().enumerate() {
                *slot = read_scalar_f32(&bytes[base + c * comp_sz..], dt, false)?;
            }
            let m = Mat4::from_cols_array(&cols);
            *dst = if m.is_finite() { m } else { Mat4::IDENTITY };
        }
    }
    Ok(out)
}

/// Evaluate glTF `animations[0]` at `anim_time` (seconds) and compute world matrices & morph weights for all nodes.
fn evaluate_gltf_pose(
    gltf_doc: &gltf::Gltf,
    buffers: &[Vec<u8>],
    anim_time: f32,
) -> (Vec<Mat4>, Vec<Mat4>, Vec<Vec<f32>>) {
    let node_count = gltf_doc.nodes().len();
    let mut local_mats = vec![Mat4::IDENTITY; node_count];
    let mut trs_t = vec![Vec3::ZERO; node_count];
    let mut trs_r = vec![Quat::IDENTITY; node_count];
    let mut trs_s = vec![Vec3::ONE; node_count];
    let mut animated = vec![false; node_count];
    let mut morph_weights: Vec<Vec<f32>> = vec![Vec::new(); node_count];

    for node in gltf_doc.nodes() {
        let idx = node.index();
        let m = Mat4::from_cols_array_2d(&node.transform().matrix());
        local_mats[idx] = if m.is_finite() { m } else { Mat4::IDENTITY };
        let (t, r, s) = node.transform().decomposed();
        trs_t[idx] = Vec3::from_array(t);
        let q = Quat::from_xyzw(r[0], r[1], r[2], r[3]);
        trs_r[idx] = if q.is_finite() && q.length_squared() > 1e-12 {
            q.normalize()
        } else {
            Quat::IDENTITY
        };
        trs_s[idx] = Vec3::from_array(s);
        if let Some(w) = node.weights().or_else(|| node.mesh().and_then(|m| m.weights())) {
            morph_weights[idx] = w.to_vec();
        }
    }

    if let Some(anim) = gltf_doc.animations().next() {
        for ch in anim.channels() {
            let nidx = ch.target().node().index();
            if nidx >= node_count {
                continue;
            }
            let sampler = ch.sampler();
            let Ok(times) = read_accessor_scalars_f32(&sampler.input(), buffers) else {
                continue;
            };
            if times.is_empty() {
                continue;
            }
            let t_min = times[0];
            let t_max = times[times.len() - 1];
            let t_eval = if times.len() == 1 || t_max <= t_min || anim_time <= t_min {
                t_min
            } else if anim_time <= t_max {
                anim_time
            } else {
                t_min + (anim_time - t_min) % (t_max - t_min)
            };

            // Locate bracket [k0, k1] such that times[k0] <= t_eval <= times[k1]
            let (k0, k1, alpha, dt) = if times.len() == 1 || t_eval <= times[0] {
                (0usize, 0usize, 0.0f32, 0.0f32)
            } else if t_eval >= times[times.len() - 1] {
                let last = times.len() - 1;
                (last, last, 0.0f32, 0.0f32)
            } else {
                let pos = times.partition_point(|&tk| tk <= t_eval);
                let i1 = pos.min(times.len() - 1);
                let i0 = i1.saturating_sub(1);
                let span = (times[i1] - times[i0]).max(1e-8);
                (i0, i1, ((t_eval - times[i0]) / span).clamp(0.0, 1.0), span)
            };

            let interp = sampler.interpolation();
            let is_cubic = matches!(interp, gltf::animation::Interpolation::CubicSpline);
            let is_step = matches!(interp, gltf::animation::Interpolation::Step);
            let out_acc = sampler.output();

            match ch.target().property() {
                gltf::animation::Property::Translation | gltf::animation::Property::Scale => {
                    let Ok(vals) = read_accessor_vecn::<3>(
                        &out_acc,
                        buffers,
                        gltf::accessor::Dimensions::Vec3,
                    ) else {
                        continue;
                    };
                    let v = if is_cubic {
                        if k1 * 3 + 2 >= vals.len() {
                            continue;
                        }
                        let v0 = Vec3::from_array(vals[k0 * 3 + 1]);
                        if k0 == k1 {
                            v0
                        } else {
                            let b0 = Vec3::from_array(vals[k0 * 3 + 2]) * dt;
                            let v1 = Vec3::from_array(vals[k1 * 3 + 1]);
                            let a1 = Vec3::from_array(vals[k1 * 3]) * dt;
                            let s = alpha;
                            let s2 = s * s;
                            let s3 = s2 * s;
                            v0 * (2.0 * s3 - 3.0 * s2 + 1.0)
                                + b0 * (s3 - 2.0 * s2 + s)
                                + v1 * (-2.0 * s3 + 3.0 * s2)
                                + a1 * (s3 - s2)
                        }
                    } else {
                        if k1 >= vals.len() {
                            continue;
                        }
                        let v0 = Vec3::from_array(vals[k0]);
                        if is_step || k0 == k1 {
                            v0
                        } else {
                            v0.lerp(Vec3::from_array(vals[k1]), alpha)
                        }
                    };
                    if v.is_finite() {
                        if matches!(ch.target().property(), gltf::animation::Property::Translation) {
                            trs_t[nidx] = v;
                        } else {
                            trs_s[nidx] = v;
                        }
                        animated[nidx] = true;
                    }
                }
                gltf::animation::Property::Rotation => {
                    let Ok(vals) = read_accessor_vecn::<4>(
                        &out_acc,
                        buffers,
                        gltf::accessor::Dimensions::Vec4,
                    ) else {
                        continue;
                    };
                    let q = if is_cubic {
                        if k1 * 3 + 2 >= vals.len() {
                            continue;
                        }
                        let v0 = Vec4::from_array(vals[k0 * 3 + 1]);
                        let res = if k0 == k1 {
                            v0
                        } else {
                            let b0 = Vec4::from_array(vals[k0 * 3 + 2]) * dt;
                            let v1 = Vec4::from_array(vals[k1 * 3 + 1]);
                            let a1 = Vec4::from_array(vals[k1 * 3]) * dt;
                            let s = alpha;
                            let s2 = s * s;
                            let s3 = s2 * s;
                            v0 * (2.0 * s3 - 3.0 * s2 + 1.0)
                                + b0 * (s3 - 2.0 * s2 + s)
                                + v1 * (-2.0 * s3 + 3.0 * s2)
                                + a1 * (s3 - s2)
                        };
                        Quat::from_xyzw(res.x, res.y, res.z, res.w)
                    } else {
                        if k1 >= vals.len() {
                            continue;
                        }
                        let q0 = Quat::from_xyzw(vals[k0][0], vals[k0][1], vals[k0][2], vals[k0][3])
                            .normalize();
                        if is_step || k0 == k1 {
                            q0
                        } else {
                            let mut q1 =
                                Quat::from_xyzw(vals[k1][0], vals[k1][1], vals[k1][2], vals[k1][3])
                                    .normalize();
                            if q0.dot(q1) < 0.0 {
                                q1 = -q1;
                            }
                            q0.slerp(q1, alpha)
                        }
                    };
                    if q.is_finite() && q.length_squared() > 1e-12 {
                        trs_r[nidx] = q.normalize();
                        animated[nidx] = true;
                    }
                }
                gltf::animation::Property::MorphTargetWeights => {
                    let Ok(vals) = read_accessor_scalars_f32(&out_acc, buffers) else {
                        continue;
                    };
                    let stride_mult = if is_cubic { 3 } else { 1 };
                    let denom = times.len().saturating_mul(stride_mult);
                    if denom == 0 || vals.len() < denom {
                        continue;
                    }
                    let k = vals.len() / denom;
                    if k == 0 {
                        continue;
                    }
                    let mut w_out = vec![0.0f32; k];
                    if is_cubic {
                        let base0 = (k0 * 3 + 1) * k;
                        let out0 = (k0 * 3 + 2) * k;
                        let in1 = (k1 * 3) * k;
                        let base1 = (k1 * 3 + 1) * k;
                        if base1 + k > vals.len() || out0 + k > vals.len() {
                            continue;
                        }
                        let s = alpha;
                        let s2 = s * s;
                        let s3 = s2 * s;
                        for (j, slot) in w_out.iter_mut().enumerate() {
                            let v0 = vals[base0 + j];
                            let v = if k0 == k1 {
                                v0
                            } else {
                                let b0 = vals[out0 + j] * dt;
                                let v1 = vals[base1 + j];
                                let a1 = vals[in1 + j] * dt;
                                v0 * (2.0 * s3 - 3.0 * s2 + 1.0)
                                    + b0 * (s3 - 2.0 * s2 + s)
                                    + v1 * (-2.0 * s3 + 3.0 * s2)
                                    + a1 * (s3 - s2)
                            };
                            if v.is_finite() {
                                *slot = v;
                            }
                        }
                    } else {
                        let b0 = k0 * k;
                        let b1 = k1 * k;
                        if b1 + k > vals.len() {
                            continue;
                        }
                        for (j, slot) in w_out.iter_mut().enumerate() {
                            let v0 = vals[b0 + j];
                            let v = if is_step || k0 == k1 {
                                v0
                            } else {
                                v0 + (vals[b1 + j] - v0) * alpha
                            };
                            if v.is_finite() {
                                *slot = v;
                            }
                        }
                    }
                    morph_weights[nidx] = w_out;
                }
            }
        }
    }

    for i in 0..node_count {
        if animated[i] {
            let m = Mat4::from_scale_rotation_translation(trs_s[i], trs_r[i], trs_t[i]);
            if m.is_finite() {
                local_mats[i] = m;
            }
        }
    }

    // Compute world matrices top-down from scene root nodes (cycle-guarded)
    let mut world_mats = local_mats.clone();
    fn dfs_world(
        node: &gltf::Node,
        parent_w: Mat4,
        local_mats: &[Mat4],
        world_mats: &mut [Mat4],
        vis: &mut [bool],
    ) {
        let idx = node.index();
        if idx >= local_mats.len() || vis[idx] {
            return;
        }
        vis[idx] = true;
        let w = parent_w * local_mats[idx];
        world_mats[idx] = if w.is_finite() { w } else { parent_w };
        for ch in node.children() {
            dfs_world(&ch, world_mats[idx], local_mats, world_mats, vis);
        }
        vis[idx] = false;
    }
    let mut vis = vec![false; local_mats.len()];
    if let Some(sc) = gltf_doc.default_scene().or_else(|| gltf_doc.scenes().next()) {
        for root in sc.nodes() {
            dfs_world(&root, Mat4::IDENTITY, &local_mats, &mut world_mats, &mut vis);
        }
    }

    (local_mats, world_mats, morph_weights)
}

/// Compute exact glTF 2.0 §3.7.3.2 joint skinning matrices in mesh-node local space:
/// `jointMat[j] = inverse(meshNodeWorld) * jointNodeWorld[j] * inverseBindMatrix[j]`.
fn compute_skin_joint_matrices(
    skin: &gltf::Skin,
    mesh_node_world: Mat4,
    node_world_mats: &[Mat4],
    buffers: &[Vec<u8>],
) -> Vec<Mat4> {
    let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
    let ibms = skin
        .inverse_bind_matrices()
        .and_then(|acc| read_accessor_mat4(&acc, buffers).ok())
        .unwrap_or_else(|| vec![Mat4::IDENTITY; joints.len()]);
    let mesh_inv = if mesh_node_world.determinant().abs() > 1e-12 {
        mesh_node_world.inverse()
    } else {
        Mat4::IDENTITY
    };
    joints
        .iter()
        .enumerate()
        .map(|(j, &j_node)| {
            let jw = node_world_mats.get(j_node).copied().unwrap_or(Mat4::IDENTITY);
            let ibm = ibms.get(j).copied().unwrap_or(Mat4::IDENTITY);
            let m = mesh_inv * jw * ibm;
            if m.is_finite() { m } else { Mat4::IDENTITY }
        })
        .collect()
}

type MeshCacheKey = (usize, usize, [u32; 6], bool, Option<usize>, u64);

fn hash_morph_weights(weights: &[f32]) -> u64 {
    if !weights.iter().any(|&w| w.is_finite() && w.abs() > 1e-7) {
        return 0;
    }
    let mut h: u64 = 14695981039346656037;
    for &w in weights {
        let bits = if w.is_finite() && w.abs() > 1e-7 { w.to_bits() as u64 } else { 0 };
        h ^= bits;
        h = h.wrapping_mul(1099511628211);
    }
    if h == 0 { 1 } else { h }
}

/// Import a `KHR_lights_punctual` light referenced by a glTF node (glTF lights shine along local `-Z`).
fn import_punctual_light(
    scene: &mut Scene,
    node_idx: usize,
    node_name: &str,
    node_world: Mat4,
    raw_nodes: Option<&Vec<Value>>,
    raw_lights: Option<&Vec<Value>>,
    imported_light_nodes: &mut [bool],
) {
    let (Some(rnodes), Some(rlights)) = (raw_nodes, raw_lights) else {
        return;
    };
    let Some(lidx) = rnodes
        .get(node_idx)
        .and_then(|n| n.get("extensions"))
        .and_then(|e| e.get("KHR_lights_punctual"))
        .and_then(|k| k.get("light"))
        .and_then(|v| v.as_u64())
    else {
        return;
    };
    let Some(slot) = imported_light_nodes.get_mut(node_idx) else {
        return;
    };
    if *slot {
        return;
    }
    *slot = true;
    let Some(ldef) = rlights.get(lidx as usize) else {
        return;
    };
    let ltype = ldef.get("type").and_then(|v| v.as_str()).unwrap_or("point");
    let lin_to_srgb = |c: f32| -> f32 {
        let x = c.clamp(0.0, 1.0);
        if x <= 0.0031308 {
            x * 12.92
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        }
    };
    let color = ldef
        .get("color")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() >= 3)
        .map(|a| {
            [
                lin_to_srgb(a[0].as_f64().unwrap_or(1.0) as f32),
                lin_to_srgb(a[1].as_f64().unwrap_or(1.0) as f32),
                lin_to_srgb(a[2].as_f64().unwrap_or(1.0) as f32),
            ]
        })
        .unwrap_or([1.0, 1.0, 1.0]);
    let intensity = ldef
        .get("intensity")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(1.0) as f32;
    let range = ldef
        .get("range")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(100.0) as f32;
    let lname = ldef
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(node_name)
        .to_string();

    let pos = node_world.w_axis.truncate();
    let dir = (Mat3::from_mat4(node_world) * Vec3::NEG_Z).normalize_or(Vec3::NEG_Y);
    let area_ext = ldef.get("extras").and_then(|e| e.get("baryAreaLight"));
    let mut light = if let Some(ae) = area_ext {
        let akind = ae.get("kind").and_then(|v| v.as_str()).unwrap_or("rectArea");
        let sz = ae
            .get("size")
            .and_then(|v| v.as_array())
            .filter(|a| a.len() >= 2)
            .map(|a| {
                [
                    (a[0].as_f64().unwrap_or(1.0) as f32).max(0.02),
                    (a[1].as_f64().unwrap_or(1.0) as f32).max(0.02),
                ]
            })
            .unwrap_or([1.0, 1.0]);
        let spread = ae
            .get("spreadDeg")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .map(|v| (v as f32).clamp(5.0, 180.0))
            .unwrap_or(180.0);
        let orig_int = ae
            .get("intensity")
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v as f32)
            .unwrap_or(intensity);
        let orig_unit = ae
            .get("unit")
            .and_then(|v| v.as_str())
            .and_then(bary_scene::LightUnit::from_str_opt)
            .unwrap_or(bary_scene::LightUnit::Legacy);
        let up = ae
            .get("up")
            .and_then(|v| v.as_array())
            .filter(|a| a.len() >= 3)
            .map(|a| {
                Vec3::new(
                    a[0].as_f64().unwrap_or(0.0) as f32,
                    a[1].as_f64().unwrap_or(1.0) as f32,
                    a[2].as_f64().unwrap_or(0.0) as f32,
                )
                .normalize_or(Vec3::Y)
            })
            .unwrap_or(Vec3::Y);
        let mut l = if akind == "diskArea" {
            Light::disk_area(LightId(0), lname, pos, pos + dir, sz[0], color, orig_int, false)
        } else {
            Light::rect_area(LightId(0), lname, pos, pos + dir, sz, color, orig_int, false)
        };
        l.direction = dir;
        l.up = up;
        l.range = range;
        l.spread_deg = spread;
        l.unit = orig_unit;
        l
    } else {
        match ltype {
            "directional" => {
                let mut l = Light::directional(LightId(0), lname, dir, color, intensity);
                l.unit = bary_scene::LightUnit::Lux;
                l
            }
            "spot" => {
                let spot = ldef.get("spot");
                let inner_rad = spot
                    .and_then(|s| s.get("innerConeAngle"))
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0) as f32;
                let outer_rad = spot
                    .and_then(|s| s.get("outerConeAngle"))
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite())
                    .unwrap_or(std::f64::consts::FRAC_PI_4) as f32;
                let mut l = Light::point(LightId(0), lname, pos, color, intensity, range);
                l.kind = LightKind::Spot;
                l.unit = bary_scene::LightUnit::Candela;
                l.direction = dir;
                l.inner_cone_deg = inner_rad.to_degrees().clamp(0.0, 89.0);
                l.outer_cone_deg = outer_rad.to_degrees().clamp(l.inner_cone_deg + 0.5, 90.0);
                l
            }
            _ => {
                let mut l = Light::point(LightId(0), lname, pos, color, intensity, range);
                l.unit = bary_scene::LightUnit::Candela;
                l
            }
        }
    };
    light.position = pos;
    let lid = scene.alloc_light_id();
    light.id = lid;
    scene.lights.insert(lid, light);
}

/// Read `EXT_mesh_gpu_instancing` per-instance TRS transforms if attached to a glTF node.
fn read_gpu_instancing_transforms(
    gltf_doc: &gltf::Gltf,
    node_idx: usize,
    raw_nodes: Option<&Vec<Value>>,
    buffers: &[Vec<u8>],
) -> Option<Vec<Transform>> {
    let attrs = raw_nodes?
        .get(node_idx)?
        .get("extensions")?
        .get("EXT_mesh_gpu_instancing")?
        .get("attributes")?
        .as_object()?;
    let get_acc = |key: &str| -> Option<gltf::Accessor> {
        let idx = attrs.get(key)?.as_u64()? as usize;
        gltf_doc.accessors().nth(idx)
    };
    let t_list = get_acc("TRANSLATION")
        .and_then(|a| read_accessor_vecn::<3>(&a, buffers, gltf::accessor::Dimensions::Vec3).ok());
    let r_list = get_acc("ROTATION")
        .and_then(|a| read_accessor_vecn::<4>(&a, buffers, gltf::accessor::Dimensions::Vec4).ok());
    let s_list = get_acc("SCALE")
        .and_then(|a| read_accessor_vecn::<3>(&a, buffers, gltf::accessor::Dimensions::Vec3).ok());
    let count = t_list
        .as_ref()
        .map(|v| v.len())
        .or_else(|| r_list.as_ref().map(|v| v.len()))
        .or_else(|| s_list.as_ref().map(|v| v.len()))?
        .min(100_000);
    if count == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let t = t_list
            .as_ref()
            .and_then(|v| v.get(i).copied())
            .map(Vec3::from_array)
            .unwrap_or(Vec3::ZERO);
        let r = r_list
            .as_ref()
            .and_then(|v| v.get(i).copied())
            .map(|q| Quat::from_xyzw(q[0], q[1], q[2], q[3]))
            .unwrap_or(Quat::IDENTITY);
        let s = s_list
            .as_ref()
            .and_then(|v| v.get(i).copied())
            .map(Vec3::from_array)
            .unwrap_or(Vec3::ONE);
        out.push(Transform::from_trs(t, r, s).sanitized());
    }
    Some(out)
}

#[allow(clippy::too_many_arguments)]
fn import_node(
    scene: &mut Scene,
    gltf_doc: &gltf::Gltf,
    node: &gltf::Node,
    parent: Option<EntityId>,
    parent_reflection: Mat4,
    buffers: &[Vec<u8>],
    node_local_mats: &[Mat4],
    node_world_mats: &[Mat4],
    node_morph_weights: &[Vec<f32>],
    raw_nodes: Option<&Vec<Value>>,
    raw_punctual_lights: Option<&Vec<Value>>,
    imported_light_nodes: &mut [bool],
    mat_map: &[Option<MaterialId>],
    mat_uv_transforms: &[Option<GltfUvTransform>],
    default_mat: Option<MaterialId>,
    imported_mesh_cache: &mut Vec<(MeshCacheKey, MeshId)>,
    visited_nodes: &mut [bool],
    created: &mut Vec<EntityId>,
) -> Result<(), IoError> {
    // Guard against cyclic node graphs in malformed glTF files
    if let Some(v) = visited_nodes.get_mut(node.index()) {
        if *v {
            return Err(IoError::Gltf(format!(
                "cycle detected in glTF node hierarchy at node {}",
                node.index()
            )));
        }
        *v = true;
    }

    let raw_local = node_local_mats
        .get(node.index())
        .copied()
        .unwrap_or_else(|| Mat4::from_cols_array_2d(&node.transform().matrix()));
    let effective_local = parent_reflection * raw_local;

    // Exact negative-scale determinant factoring:
    // If det(M) < 0, factor M = (M * F) * F where F = diag(-1, 1, 1) and det(M * F) > 0.
    // Bake F into this node's meshes (automatically flipping winding & normals outward!)
    // and propagate F into children so world positions & CCW outward winding are 100% preserved.
    let flip_x = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    let det = effective_local.determinant();
    let (local_pos_mat, mesh_bake_mat, child_reflection) = if det.is_finite() && det < 0.0 {
        (effective_local * flip_x, Some(flip_x), flip_x)
    } else {
        (effective_local, None, Mat4::IDENTITY)
    };
    let transform = if local_pos_mat.is_finite() && local_pos_mat.determinant().abs() > 1e-10 {
        Transform::from_mat4(local_pos_mat).sanitized()
    } else {
        let (t, r, s) = node.transform().decomposed();
        Transform::from_trs(
            Vec3::from_array(t),
            bary_math::Quat::from_xyzw(r[0], r[1], r[2], r[3]),
            Vec3::from_array(s).abs().max(Vec3::splat(1e-5)),
        )
        .sanitized()
    };

    let node_name = node
        .name()
        .map(|n| n.to_string())
        .unwrap_or_else(|| format!("GltfNode_{}", node.index()));

    let node_world = node_world_mats
        .get(node.index())
        .copied()
        .unwrap_or(Mat4::IDENTITY);
    import_punctual_light(
        scene,
        node.index(),
        &node_name,
        node_world,
        raw_nodes,
        raw_punctual_lights,
        imported_light_nodes,
    );
    if let Some(gltf_cam) = node.camera() {
        let cam_tf = Transform::from_mat4(node_world).sanitized();
        let fwd = (cam_tf.rotation * Vec3::NEG_Z).normalize_or(Vec3::NEG_Z);
        let up = (cam_tf.rotation * Vec3::Y).normalize_or(Vec3::Y);
        let cam = scene.active_camera_mut();
        if let Some(cname) = gltf_cam.name() {
            cam.name = cname.to_string();
        }
        cam.position = cam_tf.translation;
        cam.target = cam_tf.translation + fwd * 5.0;
        cam.up = up;
        match gltf_cam.projection() {
            gltf::camera::Projection::Perspective(persp) => {
                cam.ortho_half_height = 0.0;
                let yfov = persp.yfov();
                if yfov.is_finite() && yfov > 0.05 {
                    cam.fov_y_deg = yfov.to_degrees().clamp(5.0, 150.0);
                }
                let zn = persp.znear();
                if zn.is_finite() && zn > 0.0 {
                    cam.near = zn.clamp(1e-4, 100.0);
                }
                if let Some(zf) = persp.zfar()
                    && zf.is_finite()
                    && zf > cam.near
                {
                    cam.far = zf;
                }
            }
            gltf::camera::Projection::Orthographic(ortho) => {
                let ymag = ortho.ymag();
                cam.ortho_half_height = if ymag.is_finite() && ymag > 1e-4 { ymag } else { 5.0 };
                let zn = ortho.znear();
                if zn.is_finite() && zn > 0.0 {
                    cam.near = zn.clamp(1e-4, 100.0);
                }
                let zf = ortho.zfar();
                if zf.is_finite() && zf > cam.near {
                    cam.far = zf;
                }
            }
        }
    }

    let gpu_instances = read_gpu_instancing_transforms(gltf_doc, node.index(), raw_nodes, buffers);
    let mut this_entity_id: Option<EntityId> = None;

    if let Some(mesh) = node.mesh() {
        let gltf_mesh_idx = mesh.index();
        let skin_joints: Option<Vec<Mat4>> = node.skin().map(|skin| {
            let mesh_w = node_world_mats
                .get(node.index())
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            compute_skin_joint_matrices(&skin, mesh_w, node_world_mats, buffers)
        });
        let skin_cache_key = skin_joints.as_ref().map(|_| node.index());
        let active_morph_weights: &[f32] = node_morph_weights
            .get(node.index())
            .filter(|v| !v.is_empty())
            .map(Vec::as_slice)
            .or_else(|| mesh.weights())
            .unwrap_or(&[]);
        let morph_cache_hash = hash_morph_weights(active_morph_weights);
        let primitives: Vec<_> = mesh.primitives().collect();
        for (pidx, prim) in primitives.iter().enumerate() {
            let Some(pos_acc) = prim.get(&gltf::Semantic::Positions) else {
                continue;
            };
            let prim_mat_idx = prim.material().index();
            let uv_tf = prim_mat_idx
                .and_then(|idx| mat_uv_transforms.get(idx).copied().flatten())
                .unwrap_or_default();
            let neg_bake = mesh_bake_mat.is_some();
            let cache_key = (
                gltf_mesh_idx,
                pidx,
                uv_tf.bits_key(),
                neg_bake,
                skin_cache_key,
                morph_cache_hash,
            );

            let name = if primitives.len() == 1 {
                node_name.clone()
            } else {
                format!("{node_name}_prim{pidx}")
            };

            let mesh_id = if let Some(&(_, cached_mid)) =
                imported_mesh_cache.iter().find(|&&(k, _)| k == cache_key)
            {
                cached_mid
            } else {
                let mut positions = read_accessor_vecn::<3>(
                    &pos_acc,
                    buffers,
                    gltf::accessor::Dimensions::Vec3,
                )?;
                if positions.is_empty() {
                    continue;
                }

                let raw_indices: Vec<u32> = if let Some(idx_acc) = prim.indices() {
                    read_accessor_indices_u32(&idx_acc, buffers)?
                } else {
                    (0..positions.len() as u32).collect()
                };
                let Some(expanded_tris) = expand_primitive_triangles(prim.mode(), &raw_indices)
                else {
                    continue;
                };

                let (mut normals, had_valid_normals) =
                    if let Some(n_acc) = prim.get(&gltf::Semantic::Normals) {
                        let n = read_accessor_vecn::<3>(
                            &n_acc,
                            buffers,
                            gltf::accessor::Dimensions::Vec3,
                        )?;
                        let any_valid = n.iter().any(|v| {
                            let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
                            l2.is_finite() && l2 > 1e-12
                        });
                        (n, any_valid)
                    } else {
                        (vec![[0.0, 1.0, 0.0]; positions.len()], false)
                    };

                // Apply exact glTF 2.0 §3.7.2.1 Morph Target vertex deltas BEFORE skinning
                if morph_cache_hash != 0 {
                    let mut morphed_normals = false;
                    for (t_idx, target) in prim.morph_targets().enumerate() {
                        let w = active_morph_weights.get(t_idx).copied().unwrap_or(0.0);
                        if !w.is_finite() || w.abs() <= 1e-7 {
                            continue;
                        }
                        if let Some(dp_acc) = target.positions()
                            && let Ok(dps) = read_accessor_vecn::<3>(
                                &dp_acc,
                                buffers,
                                gltf::accessor::Dimensions::Vec3,
                            )
                        {
                            let n_v = positions.len().min(dps.len());
                            for i in 0..n_v {
                                let dp = dps[i];
                                if dp[0].is_finite() && dp[1].is_finite() && dp[2].is_finite() {
                                    positions[i][0] += w * dp[0];
                                    positions[i][1] += w * dp[1];
                                    positions[i][2] += w * dp[2];
                                }
                            }
                        }
                        if had_valid_normals
                            && let Some(dn_acc) = target.normals()
                            && let Ok(dns) = read_accessor_vecn::<3>(
                                &dn_acc,
                                buffers,
                                gltf::accessor::Dimensions::Vec3,
                            )
                        {
                            let n_v = normals.len().min(dns.len());
                            for i in 0..n_v {
                                let dn = dns[i];
                                if dn[0].is_finite() && dn[1].is_finite() && dn[2].is_finite() {
                                    normals[i][0] += w * dn[0];
                                    normals[i][1] += w * dn[1];
                                    normals[i][2] += w * dn[2];
                                }
                            }
                            morphed_normals = true;
                        }
                    }
                    if morphed_normals {
                        for n in &mut normals {
                            let v = Vec3::from_array(*n).normalize_or(Vec3::Y);
                            *n = v.to_array();
                        }
                    }
                }

                // Apply exact glTF 2.0 Linear Blend Skinning (JOINTS_0 / WEIGHTS_0) if skinned
                if let Some(ref jmats) = skin_joints
                    && !jmats.is_empty()
                    && let (Some(j_acc), Some(w_acc)) = (
                        prim.get(&gltf::Semantic::Joints(0)),
                        prim.get(&gltf::Semantic::Weights(0)),
                    )
                    && let (Ok(joints), Ok(weights)) = (
                        read_accessor_vec4_u32(&j_acc, buffers),
                        read_accessor_vecn::<4>(&w_acc, buffers, gltf::accessor::Dimensions::Vec4),
                    )
                {
                    let n_verts = positions.len().min(joints.len()).min(weights.len());
                    for i in 0..n_verts {
                        let j = joints[i];
                        let w = weights[i];
                        let w_sum = w[0] + w[1] + w[2] + w[3];
                        if w_sum <= 1e-6 || !w_sum.is_finite() {
                            continue;
                        }
                        let inv_w = 1.0 / w_sum;
                        let mut cols = [0.0f32; 16];
                        for k in 0..4 {
                            let wk = w[k] * inv_w;
                            if wk.abs() <= 1e-7 {
                                continue;
                            }
                            let jm = jmats
                                .get(j[k] as usize)
                                .copied()
                                .unwrap_or(Mat4::IDENTITY)
                                .to_cols_array();
                            for c in 0..16 {
                                cols[c] += wk * jm[c];
                            }
                        }
                        let sm = Mat4::from_cols_array(&cols);
                        if sm.is_finite() {
                            let p = sm.transform_point3(Vec3::from_array(positions[i]));
                            if p.is_finite() {
                                positions[i] = p.to_array();
                            }
                            if i < normals.len() {
                                let upper = Mat3::from_mat4(sm);
                                let n_mat = if upper.determinant().abs() > 1e-10 {
                                    upper.inverse().transpose()
                                } else {
                                    upper
                                };
                                let n = (n_mat * Vec3::from_array(normals[i]))
                                    .normalize_or(Vec3::Y);
                                if n.is_finite() {
                                    normals[i] = n.to_array();
                                }
                            }
                        }
                    }
                }

                let safe_indices = filter_valid_triangles(&positions, &expanded_tris);
                if safe_indices.is_empty() {
                    continue;
                }

                // Respect KHR_texture_transform `texCoord` (falling back to TEXCOORD_0)
                let uv_acc_opt = prim
                    .get(&gltf::Semantic::TexCoords(uv_tf.tex_coord))
                    .or_else(|| {
                        if uv_tf.tex_coord != 0 {
                            prim.get(&gltf::Semantic::TexCoords(0))
                        } else {
                            None
                        }
                    });
                let mut uvs = if let Some(uv_acc) = uv_acc_opt {
                    read_accessor_vecn::<2>(&uv_acc, buffers, gltf::accessor::Dimensions::Vec2)?
                } else {
                    vec![[0.0, 0.0]; positions.len()]
                };
                if !uv_tf.is_identity() {
                    for uv in &mut uvs {
                        *uv = uv_tf.apply(*uv);
                    }
                }

                // Optional vertex colors (`COLOR_0`: Vec4 or Vec3)
                let colors: Option<Vec<[f32; 4]>> =
                    if let Some(col_acc) = prim.get(&gltf::Semantic::Colors(0)) {
                        match col_acc.dimensions() {
                            gltf::accessor::Dimensions::Vec4 => read_accessor_vecn::<4>(
                                &col_acc,
                                buffers,
                                gltf::accessor::Dimensions::Vec4,
                            )
                            .ok(),
                            gltf::accessor::Dimensions::Vec3 => read_accessor_vecn::<3>(
                                &col_acc,
                                buffers,
                                gltf::accessor::Dimensions::Vec3,
                            )
                            .ok()
                            .map(|v| v.into_iter().map(|c| [c[0], c[1], c[2], 1.0]).collect()),
                            _ => None,
                        }
                    } else {
                        None
                    };

                let vertices: Vec<Vertex> = (0..positions.len())
                    .map(|i| {
                        let mut v = Vertex::new(
                            Vec3::from_array(positions[i]),
                            Vec3::from_array(normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0])),
                            Vec2::from_array(uvs.get(i).copied().unwrap_or([0.0, 0.0])),
                        );
                        if let Some(ref cols) = colors
                            && let Some(&c) = cols.get(i)
                        {
                            v.color = [
                                c[0].clamp(0.0, 1.0),
                                c[1].clamp(0.0, 1.0),
                                c[2].clamp(0.0, 1.0),
                                c[3].clamp(0.0, 1.0),
                            ];
                        }
                        v
                    })
                    .collect();

                let mut tri_mesh = TriMesh::from_parts(vertices, safe_indices);
                if !had_valid_normals {
                    tri_mesh.recompute_normals();
                }
                if let Some(bake) = mesh_bake_mat {
                    tri_mesh.transform_in_place(bake);
                }

                let mid = scene.add_mesh(format!("{name}_Mesh"), tri_mesh);
                imported_mesh_cache.push((cache_key, mid));
                mid
            };

            let mat_id = prim_mat_idx
                .and_then(|idx| mat_map.get(idx).copied().flatten())
                .or(default_mat);

            if let Some(ref inst_tfs) = gpu_instances {
                // EXT_mesh_gpu_instancing: mount one lightweight group node + N shared-MeshId instances!
                let group_eid = match this_entity_id {
                    Some(g) => g,
                    None => {
                        let gid = scene.alloc_entity_id();
                        scene.entities.insert(
                            gid,
                            Entity {
                                id: gid,
                                name: node_name.clone(),
                                parent,
                                transform,
                                mesh_id: None,
                                material_id: None,
                                primitive: None,
                                geo_node_graph: None,
                                rig: None,
                                rigid_body: None,
                                cloth: None,
                                visible: true,
                                locked: false,
                                tags: vec!["imported".into(), "gltf".into(), "instanced_group".into()],
                                metadata: Value::Null,
                            },
                        );
                        created.push(gid);
                        this_entity_id = Some(gid);
                        gid
                    }
                };
                for (inst_i, &itf) in inst_tfs.iter().enumerate() {
                    let eid = scene.alloc_entity_id();
                    scene.entities.insert(
                        eid,
                        Entity {
                            id: eid,
                            name: format!("{name}_inst{inst_i}"),
                            parent: Some(group_eid),
                            transform: itf,
                            mesh_id: Some(mesh_id),
                            material_id: mat_id,
                            primitive: None,
                            geo_node_graph: None,
                            rig: None,
                            rigid_body: None,
                            cloth: None,
                            visible: true,
                            locked: false,
                            tags: vec!["imported".into(), "gltf".into(), "gpu_instance".into()],
                            metadata: Value::Null,
                        },
                    );
                    created.push(eid);
                }
            } else {
                let eid = scene.alloc_entity_id();
                scene.entities.insert(
                    eid,
                    Entity {
                        id: eid,
                        name,
                        parent,
                        transform,
                        mesh_id: Some(mesh_id),
                        material_id: mat_id,
                        primitive: None,
                        geo_node_graph: None,
                        rig: None,
                        rigid_body: None,
                        cloth: None,
                        visible: true,
                        locked: false,
                        tags: vec!["imported".into(), "gltf".into()],
                        metadata: Value::Null,
                    },
                );
                created.push(eid);
                if this_entity_id.is_none() {
                    this_entity_id = Some(eid);
                }
            }
        }
    } else if (!imported_light_nodes.get(node.index()).copied().unwrap_or(false) && node.camera().is_none())
        || node.children().next().is_some()
    {
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: node_name,
                parent,
                transform,
                mesh_id: None,
                material_id: None,
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec!["imported".into(), "group".into()],
                metadata: Value::Null,
            },
        );
        created.push(eid);
        this_entity_id = Some(eid);
    }

    let child_parent = this_entity_id.or(parent);
    for child in node.children() {
        import_node(
            scene,
            gltf_doc,
            &child,
            child_parent,
            child_reflection,
            buffers,
            node_local_mats,
            node_world_mats,
            node_morph_weights,
            raw_nodes,
            raw_punctual_lights,
            imported_light_nodes,
            mat_map,
            mat_uv_transforms,
            default_mat,
            imported_mesh_cache,
            visited_nodes,
            created,
        )?;
    }

    if let Some(v) = visited_nodes.get_mut(node.index()) {
        *v = false;
    }
    Ok(())
}
} // mod import_impl

/// Export all visible entities (preserving parent-child hierarchies & negative-scale safety),
/// PBR materials (including all 4 core textures, `alphaMode`, `alphaCutoff`, `doubleSided`,
/// `KHR_materials_emissive_strength`, `KHR_materials_transmission`, `KHR_materials_ior`,
/// and `KHR_materials_clearcoat`), and embedded PNG textures to a self-contained `.glb` buffer.
#[inline(never)]
fn gltf_srgb3_to_lin(rgb: [f32; 3], scale: f32) -> [f32; 3] {
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        let x = rgb[i].clamp(0.0, 1.0);
        let l = if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        };
        out[i] = l * scale;
    }
    out
}

#[inline(never)]
fn gltf_tex_ref(idx: usize) -> Value {
    json_kv(&[("index", Value::from(idx))])
}

#[inline(never)]
fn push_gltf_ext(
    exts: &mut Vec<&'static str>,
    map: &mut serde_json::Map<String, Value>,
    name: &'static str,
    val: Value,
) {
    if !exts.contains(&name) {
        exts.push(name);
    }
    map.insert(name.into(), val);
}

#[inline(never)]
fn push_gltf_ext_f32(
    exts: &mut Vec<&'static str>,
    map: &mut serde_json::Map<String, Value>,
    ext: &'static str,
    key: &'static str,
    val: f32,
) {
    let mut obj = serde_json::Map::new();
    obj.insert(key.into(), Value::from(val));
    push_gltf_ext(exts, map, ext, Value::Object(obj));
}

#[inline(never)]
fn json_f32s(vals: &[f32]) -> Value {
    Value::Array(vals.iter().map(|&v| Value::from(v)).collect())
}

#[inline(never)]
fn json_usizes(vals: &[usize]) -> Value {
    Value::Array(vals.iter().map(|&v| Value::from(v)).collect())
}

#[inline(never)]
fn json_set(obj: &mut Value, key: &str, val: Value) {
    if let Value::Object(m) = obj {
        m.insert(key.into(), val);
    }
}

#[inline(never)]
fn json_kv(pairs: &[(&str, Value)]) -> Value {
    let mut m = serde_json::Map::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert((*k).into(), v.clone());
    }
    Value::Object(m)
}

#[inline(never)]
pub fn export_glb_bytes(scene: &Scene) -> Result<Vec<u8>, IoError> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut gltf_images = Vec::new();
    let mut gltf_textures = Vec::new();
    let mut gltf_materials = Vec::new();
    let mut gltf_meshes = Vec::new();
    let mut gltf_nodes: Vec<Value> = Vec::new();
    let mut extensions_used: Vec<&'static str> = Vec::new();

    let align4 = |buf: &mut Vec<u8>| {
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    };

    // 1. Pack textures as embedded PNG buffer views (deduplicating identical name+dimensions+pixels)
    let mut tex_idx_map: Vec<(TextureId, usize)> = Vec::new();
    let mut packed_tex_dedup: Vec<(String, u32, u32, TextureId, usize)> = Vec::new();
    for (&tid, tex) in &scene.textures {
        if let Some(&(_, _, _, _, existing_t_idx)) = packed_tex_dedup.iter().find(|(n, w, h, orig_tid, _)| {
            *n == tex.name
                && *w == tex.width
                && *h == tex.height
                && scene
                    .textures
                    .get(orig_tid)
                    .is_some_and(|orig| orig.pixels == tex.pixels)
        }) {
            tex_idx_map.push((tid, existing_t_idx));
            continue;
        }
        if let Ok(png_bytes) = crate::png_enc::encode_rgba8_png(tex.width, tex.height, &tex.pixels) {
            align4(&mut bin);
            let byte_offset = bin.len();
            bin.extend_from_slice(&png_bytes);
            let bv_idx = buffer_views.len();
            buffer_views.push(json_kv(&[
                ("buffer", Value::from(0u32)),
                ("byteOffset", Value::from(byte_offset)),
                ("byteLength", Value::from(png_bytes.len())),
            ]));
            let img_idx = gltf_images.len();
            gltf_images.push(json_kv(&[
                ("name", Value::from(tex.name.as_str())),
                ("mimeType", Value::from("image/png")),
                ("bufferView", Value::from(bv_idx)),
            ]));
            let t_idx = gltf_textures.len();
            gltf_textures.push(json_kv(&[("source", Value::from(img_idx))]));
            tex_idx_map.push((tid, t_idx));
            packed_tex_dedup.push((tex.name.clone(), tex.width, tex.height, tid, t_idx));
        }
    }
    let find_tex = |tid: TextureId| -> Option<usize> {
        tex_idx_map.iter().find(|e| e.0 == tid).map(|e| e.1)
    };

    // 2. Pack PBR materials + all 4 core texture slots + KHR_* extensions
    let mut mat_idx_map: Vec<(MaterialId, usize)> = Vec::new();
    for (&mid, mat) in &scene.materials {
        let bc3 = gltf_srgb3_to_lin([mat.base_color[0], mat.base_color[1], mat.base_color[2]], 1.0);
        let base_color_linear = [bc3[0], bc3[1], bc3[2], mat.base_color[3].clamp(0.0, 1.0)];
        let mut pbr = json_kv(&[
            ("baseColorFactor", json_f32s(&base_color_linear)),
            ("metallicFactor", Value::from(mat.metallic.clamp(0.0, 1.0))),
            ("roughnessFactor", Value::from(mat.roughness.clamp(0.0, 1.0))),
        ]);
        if let Some(tid) = mat.albedo_texture
            && let Some(t_idx) = find_tex(tid)
        {
            pbr["baseColorTexture"] = gltf_tex_ref(t_idx);
        }
        if let Some(tid) = mat.metallic_roughness_texture
            && let Some(t_idx) = find_tex(tid)
        {
            pbr["metallicRoughnessTexture"] = gltf_tex_ref(t_idx);
        }

        let has_emissive_color =
            mat.emissive[0] > 0.0 || mat.emissive[1] > 0.0 || mat.emissive[2] > 0.0;
        let has_emissive = mat.emissive_strength > 0.0
            && (has_emissive_color || mat.emissive_texture.is_some());
        let emissive_factor = if has_emissive_color && mat.emissive_strength > 0.0 {
            gltf_srgb3_to_lin(mat.emissive, 1.0)
        } else if mat.emissive_texture.is_some() && mat.emissive_strength > 0.0 {
            [1.0, 1.0, 1.0]
        } else {
            [0.0, 0.0, 0.0]
        };

        let alpha_mode_str = match mat.alpha_mode {
            AlphaMode::Opaque => "OPAQUE",
            AlphaMode::Mask => "MASK",
            AlphaMode::Blend => "BLEND",
        };

        let mut mat_obj = json_kv(&[
            ("name", Value::from(mat.name.as_str())),
            ("pbrMetallicRoughness", pbr),
            ("emissiveFactor", json_f32s(&emissive_factor)),
            ("alphaMode", Value::from(alpha_mode_str)),
            ("doubleSided", Value::from(mat.double_sided)),
        ]);
        if mat.alpha_mode == AlphaMode::Mask {
            mat_obj["alphaCutoff"] = Value::from(mat.alpha_cutoff.clamp(0.0, 1.0));
        }
        if let Some(tid) = mat.normal_texture
            && let Some(t_idx) = find_tex(tid)
        {
            mat_obj["normalTexture"] = if (mat.normal_scale - 1.0).abs() > 1e-4 {
                json_kv(&[("index", Value::from(t_idx)), ("scale", Value::from(mat.normal_scale))])
            } else {
                gltf_tex_ref(t_idx)
            };
        }
        if let Some(tid) = mat.metallic_roughness_texture
            && let Some(t_idx) = find_tex(tid)
            && let Some(td) = scene.textures.get(&tid)
            && td.pixels.chunks_exact(4).any(|px| px[0] > 0)
            && td.pixels.chunks_exact(4).any(|px| px[0] < 252)
        {
            mat_obj["occlusionTexture"] = gltf_tex_ref(t_idx);
        }
        if let Some(tid) = mat.emissive_texture
            && let Some(t_idx) = find_tex(tid)
        {
            mat_obj["emissiveTexture"] = gltf_tex_ref(t_idx);
        }

        let mut ext_map = serde_json::Map::new();
        if mat.unlit {
            push_gltf_ext(&mut extensions_used, &mut ext_map, "KHR_materials_unlit", Value::Object(serde_json::Map::new()));
        }
        if has_emissive && (mat.emissive_strength - 1.0).abs() > 1e-4 {
            push_gltf_ext_f32(&mut extensions_used, &mut ext_map, "KHR_materials_emissive_strength", "emissiveStrength", mat.emissive_strength.max(0.0));
        }
        if mat.transmission > 1e-5 {
            push_gltf_ext_f32(&mut extensions_used, &mut ext_map, "KHR_materials_transmission", "transmissionFactor", mat.transmission.clamp(0.0, 1.0));
        }
        if (mat.ior - 1.5).abs() > 1e-4 {
            push_gltf_ext_f32(&mut extensions_used, &mut ext_map, "KHR_materials_ior", "ior", mat.ior.clamp(1.0, 4.0));
        }
        if mat.clearcoat > 1e-5 {
            push_gltf_ext(&mut extensions_used, &mut ext_map, "KHR_materials_clearcoat", json_kv(&[
                ("clearcoatFactor", Value::from(mat.clearcoat.clamp(0.0, 1.0))),
                ("clearcoatRoughnessFactor", Value::from(mat.clearcoat_roughness.clamp(0.0, 1.0))),
            ]));
        }
        if mat.sheen > 1e-5 {
            let s = mat.sheen.clamp(0.0, 1.0);
            push_gltf_ext(&mut extensions_used, &mut ext_map, "KHR_materials_sheen", json_kv(&[
                ("sheenColorFactor", json_f32s(&gltf_srgb3_to_lin(mat.sheen_tint, s))),
                ("sheenRoughnessFactor", Value::from(mat.sheen_roughness.clamp(0.0, 1.0))),
            ]));
        }
        let abs_min = mat.absorption_color[0].min(mat.absorption_color[1]).min(mat.absorption_color[2]);
        if mat.transmission > 1e-5 && abs_min < 0.995 && mat.absorption_distance < 50.0 {
            push_gltf_ext(&mut extensions_used, &mut ext_map, "KHR_materials_volume", json_kv(&[
                ("thicknessFactor", Value::from(1.0f32)),
                ("attenuationDistance", Value::from(mat.absorption_distance.clamp(0.001, 1000.0))),
                ("attenuationColor", json_f32s(&gltf_srgb3_to_lin(mat.absorption_color, 1.0))),
            ]));
        }
        if mat.anisotropy > 1e-5 {
            let mut aobj = serde_json::Map::new();
            aobj.insert("anisotropyStrength".into(), Value::from(mat.anisotropy.clamp(0.0, 1.0)));
            if mat.anisotropy_rotation.abs() > 1e-5 {
                aobj.insert("anisotropyRotation".into(), Value::from(mat.anisotropy_rotation));
            }
            if let Some(tid) = mat.anisotropy_texture
                && let Some(t_idx) = find_tex(tid)
            {
                aobj.insert("anisotropyTexture".into(), gltf_tex_ref(t_idx));
            }
            push_gltf_ext(&mut extensions_used, &mut ext_map, "KHR_materials_anisotropy", Value::Object(aobj));
        }
        if mat.iridescence > 1e-5 {
            push_gltf_ext(&mut extensions_used, &mut ext_map, "KHR_materials_iridescence", json_kv(&[
                ("iridescenceFactor", Value::from(mat.iridescence.clamp(0.0, 1.0))),
                ("iridescenceIor", Value::from(mat.iridescence_ior.clamp(1.0, 2.5))),
                ("iridescenceThicknessMaximum", Value::from(mat.iridescence_thickness_nm.clamp(0.0, 1200.0))),
            ]));
        }
        let spec_min = mat.specular_color[0]
            .min(mat.specular_color[1])
            .min(mat.specular_color[2]);
        if (mat.specular_factor - 1.0).abs() > 1e-4 || spec_min < 0.995 {
            let mut sobj = serde_json::Map::new();
            if (mat.specular_factor - 1.0).abs() > 1e-4 {
                sobj.insert("specularFactor".into(), Value::from(mat.specular_factor.clamp(0.0, 1.0)));
            }
            if spec_min < 0.995 {
                sobj.insert("specularColorFactor".into(), json_f32s(&gltf_srgb3_to_lin(mat.specular_color, 1.0)));
            }
            push_gltf_ext(&mut extensions_used, &mut ext_map, "KHR_materials_specular", Value::Object(sobj));
        }
        if mat.dispersion > 1e-5 {
            let gltf_disp = (40.0 * mat.dispersion / (mat.ior - 1.0).max(0.05)).clamp(0.0, 20.0);
            push_gltf_ext_f32(&mut extensions_used, &mut ext_map, "KHR_materials_dispersion", "dispersion", gltf_disp);
        }
        if !ext_map.is_empty() {
            mat_obj["extensions"] = Value::Object(ext_map);
        }
        if mat.subsurface > 1e-4 {
            mat_obj["extras"] = json_kv(&[(
                "bary",
                json_kv(&[
                    ("subsurface", Value::from(mat.subsurface.clamp(0.0, 1.0))),
                    (
                        "subsurfaceColor",
                        json_f32s(&gltf_srgb3_to_lin(mat.subsurface_color, 1.0)),
                    ),
                    (
                        "subsurfaceRadius",
                        json_f32s(&[
                            mat.subsurface_radius[0].max(0.0),
                            mat.subsurface_radius[1].max(0.0),
                            mat.subsurface_radius[2].max(0.0),
                        ]),
                    ),
                ]),
            )]);
        }

        let idx = gltf_materials.len();
        gltf_materials.push(mat_obj);
        mat_idx_map.push((mid, idx));
    }

    // 3. Build parent-child export tree (sorted Vec + binary search -> zero BTreeMap monomorphization bloat)
    let mut children_map: Vec<(EntityId, Vec<EntityId>)> = Vec::new();
    let mut root_entities: Vec<EntityId> = Vec::new();
    for (&eid, ent) in &scene.entities {
        if let Some(pid) = ent.parent
            && scene.entities.contains_key(&pid)
        {
            match children_map.binary_search_by_key(&pid, |&(k, _)| k) {
                Ok(i) => children_map[i].1.push(eid),
                Err(i) => children_map.insert(i, (pid, vec![eid])),
            }
        } else {
            root_entities.push(eid);
        }
    }

    let mut exportable_yes: Vec<EntityId> = Vec::new();
    let mut exportable_no: Vec<EntityId> = Vec::new();
    #[cfg(feature = "full-io")]
    let mut animated_entities: Vec<EntityId> = Vec::new();
    #[cfg(feature = "full-io")]
    for track in &scene.animation.tracks {
        if track.keyframes.is_empty() {
            continue;
        }
        let eid = match track.target {
            TrackTarget::EntityTranslation { entity_id }
            | TrackTarget::EntityRotationEuler { entity_id }
            | TrackTarget::EntityScale { entity_id } => entity_id,
            _ => continue,
        };
        if !animated_entities.contains(&eid) {
            animated_entities.push(eid);
        }
    }

    let mut export_ctx = GlbExportContext {
        scene,
        bin: &mut bin,
        buffer_views: &mut buffer_views,
        accessors: &mut accessors,
        gltf_meshes: &mut gltf_meshes,
        gltf_nodes: &mut gltf_nodes,
        mat_idx_map: &mat_idx_map,
        mesh_cache: Vec::new(),
        children_map: &children_map,
        used_gpu_instancing: false,
        #[cfg(feature = "full-io")]
        animated_entities,
        #[cfg(feature = "full-io")]
        entity_node_map: Vec::new(),
    };

    let mut visited_export: Vec<EntityId> = Vec::new();
    let mut root_nodes = export_ctx.export_sibling_list(
        &root_entities,
        Mat4::IDENTITY,
        &mut exportable_yes,
        &mut exportable_no,
        &mut visited_export,
    );
    if export_ctx.used_gpu_instancing && !extensions_used.contains(&"EXT_mesh_gpu_instancing") {
        extensions_used.push("EXT_mesh_gpu_instancing");
    }

    #[cfg(feature = "full-io")]
    let gltf_animations = export_ctx.export_animations();

    // 4. Export enabled lights (Directional / Point / Spot + flux-conserving RectArea/DiskArea) via KHR_lights_punctual
    let mut khr_lights: Vec<Value> = Vec::new();
    for light in scene.lights.values() {
        if !light.enabled {
            continue;
        }
        let is_area = matches!(light.kind, LightKind::RectArea | LightKind::DiskArea);
        let ltype = match light.kind {
            LightKind::Directional => "directional",
            LightKind::Point => "point",
            LightKind::Spot | LightKind::RectArea | LightKind::DiskArea => "spot",
        };
        let exported_intensity = if is_area {
            // Preserve equivalent axial candela (radiance * area * 683 lm/W) for standard glTF viewers
            light.effective_radiometric_intensity() * light.emitter_area() * bary_scene::LUMENS_PER_WATT
        } else {
            light.to_khr_punctual_intensity()
        };
        let mut lobj = json_kv(&[
            ("name", Value::from(light.name.as_str())),
            ("type", Value::from(ltype)),
            ("color", json_f32s(&gltf_srgb3_to_lin(light.color, 1.0))),
            ("intensity", Value::from(exported_intensity)),
        ]);
        if !matches!(light.kind, LightKind::Directional) && light.range > 0.0 {
            lobj["range"] = Value::from(light.range);
        }
        if light.kind == LightKind::Spot {
            lobj["spot"] = json_kv(&[
                ("innerConeAngle", Value::from(light.inner_cone_deg.to_radians().clamp(0.0, 1.55))),
                ("outerConeAngle", Value::from(light.outer_cone_deg.to_radians().clamp(0.01, 1.57))),
            ]);
        } else if is_area {
            let outer_rad = (light.spread_deg.clamp(5.0, 178.0) * 0.5).to_radians().clamp(0.05, 1.56);
            let inner_rad = (outer_rad * 0.65).clamp(0.0, outer_rad - 0.02);
            lobj["spot"] = json_kv(&[
                ("innerConeAngle", Value::from(inner_rad)),
                ("outerConeAngle", Value::from(outer_rad)),
            ]);
            #[cfg(feature = "full-io")]
            {
                let akind = if light.kind == LightKind::DiskArea { "diskArea" } else { "rectArea" };
                let sz = if light.kind == LightKind::DiskArea {
                    let d = light.size[0].max(0.02);
                    [d, d]
                } else {
                    [light.size[0].max(0.02), light.size[1].max(0.02)]
                };
                lobj["extras"] = json_kv(&[(
                    "baryAreaLight",
                    json_kv(&[
                        ("kind", Value::from(akind)),
                        ("size", json_f32s(&sz)),
                        ("up", json_f32s(&light.up.normalize_or(Vec3::Y).to_array())),
                        ("spreadDeg", Value::from(light.spread_deg.clamp(5.0, 180.0))),
                        ("intensity", Value::from(light.intensity)),
                        ("unit", Value::from(light.unit.as_str())),
                    ]),
                )]);
            }
        }
        let l_idx = khr_lights.len();
        khr_lights.push(lobj);
        let dir = light.direction.normalize_or(Vec3::NEG_Y);
        let rot = bary_math::Quat::from_rotation_arc(Vec3::NEG_Z, dir);
        let n_idx = gltf_nodes.len();
        gltf_nodes.push(json_kv(&[
            ("name", Value::from(light.name.as_str())),
            ("translation", json_f32s(&light.position.to_array())),
            ("rotation", json_f32s(&[rot.x, rot.y, rot.z, rot.w])),
            ("extensions", json_kv(&[("KHR_lights_punctual", json_kv(&[("light", Value::from(l_idx))]))])),
        ]));
        root_nodes.push(n_idx);
    }
    if !khr_lights.is_empty() && !extensions_used.contains(&"KHR_lights_punctual") {
        extensions_used.push("KHR_lights_punctual");
    }

    // 5. Export active camera via standard glTF 2.0 `cameras` (right-handed Y-up, local -Z forward)
    let mut gltf_cameras: Vec<Value> = Vec::new();
    if let Some(cam) = scene.cameras.get(&scene.active_camera) {
        let fwd = (cam.target - cam.position).normalize_or(Vec3::NEG_Z);
        let mut up = cam.up.normalize_or(Vec3::Y);
        if fwd.dot(up).abs() > 0.999 {
            up = if fwd.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
        }
        let right = fwd.cross(up).normalize_or(Vec3::X);
        let rot = bary_math::Quat::from_mat3(&bary_math::Mat3::from_cols(
            right,
            right.cross(fwd).normalize_or(Vec3::Y),
            -fwd,
        ))
        .normalize();
        let znear = cam.near.max(1e-4);
        let zfar = cam.far.max(znear + 0.1);
        #[cfg(feature = "full-io")]
        let cam_obj = if cam.is_orthographic() {
            let ymag = cam.ortho_half_height;
            json_kv(&[
                ("name", Value::from(cam.name.as_str())),
                ("type", Value::from("orthographic")),
                ("orthographic", json_kv(&[
                    ("xmag", Value::from(ymag * (16.0 / 9.0))),
                    ("ymag", Value::from(ymag)),
                    ("znear", Value::from(znear)),
                    ("zfar", Value::from(zfar)),
                ])),
            ])
        } else {
            json_kv(&[
                ("name", Value::from(cam.name.as_str())),
                ("type", Value::from("perspective")),
                ("perspective", json_kv(&[
                    ("yfov", Value::from(cam.fov_y_deg.clamp(5.0, 150.0).to_radians())),
                    ("znear", Value::from(znear)),
                    ("zfar", Value::from(zfar)),
                ])),
            ])
        };
        #[cfg(not(feature = "full-io"))]
        let cam_obj = json_kv(&[
            ("name", Value::from(cam.name.as_str())),
            ("type", Value::from("perspective")),
            ("perspective", json_kv(&[
                ("yfov", Value::from(cam.fov_y_deg.clamp(5.0, 150.0).to_radians())),
                ("znear", Value::from(znear)),
                ("zfar", Value::from(zfar)),
            ])),
        ]);
        gltf_cameras.push(cam_obj);
        let c_node = gltf_nodes.len();
        gltf_nodes.push(json_kv(&[
            ("name", Value::from(cam.name.as_str())),
            ("camera", Value::from(0u32)),
            ("translation", json_f32s(&cam.position.to_array())),
            ("rotation", json_f32s(&[rot.x, rot.y, rot.z, rot.w])),
        ]));
        root_nodes.push(c_node);
    }

    align4(&mut bin);

    let mut gltf_doc = json_kv(&[
        ("asset", json_kv(&[
            ("version", Value::from("2.0")),
            ("generator", Value::from("Bary Studio glTF 2.0 Exporter")),
        ])),
        ("scene", Value::from(0u32)),
        ("scenes", Value::Array(vec![json_kv(&[
            ("name", Value::from(scene.name.as_str())),
            ("nodes", Value::Array(root_nodes.into_iter().map(Value::from).collect())),
        ])])),
        ("nodes", Value::Array(gltf_nodes)),
        ("meshes", Value::Array(gltf_meshes)),
        ("materials", Value::Array(gltf_materials)),
        ("accessors", Value::Array(accessors)),
        ("bufferViews", Value::Array(buffer_views)),
        ("buffers", Value::Array(vec![json_kv(&[("byteLength", Value::from(bin.len()))])])),
    ]);
    if !gltf_cameras.is_empty() {
        gltf_doc["cameras"] = Value::Array(gltf_cameras);
    }
    #[cfg(feature = "full-io")]
    if !gltf_animations.is_empty() {
        gltf_doc["animations"] = Value::Array(gltf_animations);
    }
    if !gltf_images.is_empty() {
        gltf_doc["images"] = Value::Array(gltf_images);
        gltf_doc["textures"] = Value::Array(gltf_textures);
    }
    if !khr_lights.is_empty() {
        gltf_doc["extensions"] = json_kv(&[(
            "KHR_lights_punctual",
            json_kv(&[("lights", Value::Array(khr_lights))]),
        )]);
    }
    if !extensions_used.is_empty() {
        crate::svg_blueprint::heapsort_by(&mut extensions_used, |a, b| a > b);
        gltf_doc["extensionsUsed"] = Value::Array(extensions_used.into_iter().map(Value::from).collect());
    }

    let mut json_bytes = serde_json::to_vec(&gltf_doc)?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let total_length = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_length);
    glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total_length as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    glb.extend_from_slice(&bin);
    Ok(glb)
}

fn entity_has_valid_mesh(scene: &Scene, eid: EntityId) -> bool {
    let Some(ent) = scene.entities.get(&eid) else {
        return false;
    };
    let Some(mid) = ent.mesh_id else {
        return false;
    };
    scene
        .meshes
        .get(&mid)
        .is_some_and(|a| !a.mesh.vertices.is_empty() && a.mesh.indices.len() >= 3)
}

fn children_of(children_map: &[(EntityId, Vec<EntityId>)], pid: EntityId) -> &[EntityId] {
    match children_map.binary_search_by_key(&pid, |&(k, _)| k) {
        Ok(i) => &children_map[i].1,
        Err(_) => &[],
    }
}

fn is_entity_exportable(
    scene: &Scene,
    eid: EntityId,
    children_map: &[(EntityId, Vec<EntityId>)],
    memo_yes: &mut Vec<EntityId>,
    memo_no: &mut Vec<EntityId>,
    visiting: &mut Vec<EntityId>,
) -> bool {
    if memo_yes.contains(&eid) {
        return true;
    }
    if memo_no.contains(&eid) {
        return false;
    }
    if visiting.contains(&eid) {
        return false;
    }
    visiting.push(eid);
    let result = if !scene.is_effectively_visible(eid) {
        false
    } else if entity_has_valid_mesh(scene, eid) {
        true
    } else {
        children_of(children_map, eid)
            .iter()
            .any(|&cid| is_entity_exportable(scene, cid, children_map, memo_yes, memo_no, visiting))
    };
    visiting.pop();
    if result {
        memo_yes.push(eid);
    } else {
        memo_no.push(eid);
    }
    result
}

type ExportMeshKey = (MeshId, Option<MaterialId>, bool);

struct GlbExportContext<'a> {
    scene: &'a Scene,
    bin: &'a mut Vec<u8>,
    buffer_views: &'a mut Vec<Value>,
    accessors: &'a mut Vec<Value>,
    gltf_meshes: &'a mut Vec<Value>,
    gltf_nodes: &'a mut Vec<Value>,
    mat_idx_map: &'a [(MaterialId, usize)],
    mesh_cache: Vec<(ExportMeshKey, usize)>,
    children_map: &'a [(EntityId, Vec<EntityId>)],
    used_gpu_instancing: bool,
    #[cfg(feature = "full-io")]
    animated_entities: Vec<EntityId>,
    #[cfg(feature = "full-io")]
    entity_node_map: Vec<(EntityId, usize)>,
}

impl GlbExportContext<'_> {
    fn align4(&mut self) {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn push_bv_accessor(
        &mut self,
        byte_offset: usize,
        byte_length: usize,
        target: u32,
        comp_type: u32,
        count: usize,
        acc_type: &'static str,
        minmax: Option<([f32; 3], [f32; 3])>,
    ) -> usize {
        let bv = self.buffer_views.len();
        let mut bv_obj = json_kv(&[
            ("buffer", Value::from(0u32)),
            ("byteOffset", Value::from(byte_offset)),
            ("byteLength", Value::from(byte_length)),
        ]);
        if target != 0 {
            json_set(&mut bv_obj, "target", Value::from(target));
        }
        self.buffer_views.push(bv_obj);
        let acc_idx = self.accessors.len();
        let mut acc = json_kv(&[
            ("bufferView", Value::from(bv)),
            ("componentType", Value::from(comp_type)),
            ("count", Value::from(count)),
            ("type", Value::from(acc_type)),
        ]);
        if let Some((mn, mx)) = minmax {
            json_set(&mut acc, "min", json_f32s(&mn));
            json_set(&mut acc, "max", json_f32s(&mx));
        }
        self.accessors.push(acc);
        acc_idx
    }

    fn pack_mesh(
        &mut self,
        mid: MeshId,
        material_id: Option<MaterialId>,
        neg_det: bool,
    ) -> Option<usize> {
        let cache_key = (mid, material_id, neg_det);
        if let Some(&(_, cached_idx)) = self.mesh_cache.iter().find(|(k, _)| *k == cache_key) {
            return Some(cached_idx);
        }
        let asset = self.scene.meshes.get(&mid)?;
        if asset.mesh.vertices.is_empty() || asset.mesh.indices.len() < 3 {
            return None;
        }
        let flip_x = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let export_mesh_cow = if neg_det {
            std::borrow::Cow::Owned(asset.mesh.transformed(flip_x))
        } else {
            std::borrow::Cow::Borrowed(&asset.mesh)
        };
        let (dedup_verts, dedup_indices) = deduplicate_gltf_mesh(&export_mesh_cow);
        if dedup_verts.is_empty() || dedup_indices.len() < 3 {
            return None;
        }

        // Positions
        let mut pos_min = [f32::INFINITY; 3];
        let mut pos_max = [f32::NEG_INFINITY; 3];
        self.align4();
        let pos_off = self.bin.len();
        for v in &dedup_verts {
            let p = [
                if v.position[0].is_finite() { v.position[0] } else { 0.0 },
                if v.position[1].is_finite() { v.position[1] } else { 0.0 },
                if v.position[2].is_finite() { v.position[2] } else { 0.0 },
            ];
            for k in 0..3 {
                pos_min[k] = pos_min[k].min(p[k]);
                pos_max[k] = pos_max[k].max(p[k]);
            }
            self.bin.extend_from_slice(bytemuck::bytes_of(&p));
        }
        let pos_acc = self.push_bv_accessor(
            pos_off,
            dedup_verts.len() * 12,
            34962,
            5126,
            dedup_verts.len(),
            "VEC3",
            Some((pos_min, pos_max)),
        );

        // Normals
        self.align4();
        let norm_off = self.bin.len();
        for v in &dedup_verts {
            let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array();
            self.bin.extend_from_slice(bytemuck::bytes_of(&n));
        }
        let norm_acc = self.push_bv_accessor(
            norm_off,
            dedup_verts.len() * 12,
            34962,
            5126,
            dedup_verts.len(),
            "VEC3",
            None,
        );

        // UVs
        self.align4();
        let uv_off = self.bin.len();
        for v in &dedup_verts {
            let uv = [
                if v.uv[0].is_finite() { v.uv[0] } else { 0.0 },
                if v.uv[1].is_finite() { v.uv[1] } else { 0.0 },
            ];
            self.bin.extend_from_slice(bytemuck::bytes_of(&uv));
        }
        let uv_acc = self.push_bv_accessor(
            uv_off,
            dedup_verts.len() * 8,
            34962,
            5126,
            dedup_verts.len(),
            "VEC2",
            None,
        );

        // Optional compact normalized U8 `COLOR_0` (4 bytes/vertex) only when non-white vertex colors are present
        let has_vert_colors = dedup_verts.iter().any(|v| {
            (v.color[0] - 1.0).abs() > 1e-4
                || (v.color[1] - 1.0).abs() > 1e-4
                || (v.color[2] - 1.0).abs() > 1e-4
                || (v.color[3] - 1.0).abs() > 1e-4
        });
        let color_acc = if has_vert_colors {
            self.align4();
            let col_off = self.bin.len();
            for v in &dedup_verts {
                for ch in v.color {
                    let b = if ch.is_finite() {
                        (ch.clamp(0.0, 1.0) * 255.0).round() as u8
                    } else {
                        255
                    };
                    self.bin.push(b);
                }
            }
            let acc = self.push_bv_accessor(
                col_off,
                dedup_verts.len() * 4,
                34962,
                5121,
                dedup_verts.len(),
                "VEC4",
                None,
            );
            json_set(&mut self.accessors[acc], "normalized", Value::Bool(true));
            Some(acc)
        } else {
            None
        };

        // Indices: compact u16 (componentType 5123) whenever <= 65535 vertices, else u32 (5125)
        self.align4();
        let idx_off = self.bin.len();
        let (idx_comp_type, idx_byte_len) = if dedup_verts.len() <= u16::MAX as usize {
            for &ix in &dedup_indices {
                self.bin.extend_from_slice(&(ix as u16).to_le_bytes());
            }
            (5123u32, dedup_indices.len() * 2)
        } else {
            self.bin.extend_from_slice(bytemuck::cast_slice(&dedup_indices));
            (5125u32, dedup_indices.len() * 4)
        };
        let idx_acc = self.push_bv_accessor(
            idx_off,
            idx_byte_len,
            34963,
            idx_comp_type,
            dedup_indices.len(),
            "SCALAR",
            None,
        );

        let mut attrs = json_kv(&[
            ("POSITION", Value::from(pos_acc)),
            ("NORMAL", Value::from(norm_acc)),
            ("TEXCOORD_0", Value::from(uv_acc)),
        ]);
        if let Some(c_acc) = color_acc {
            json_set(&mut attrs, "COLOR_0", Value::from(c_acc));
        }
        let mut prim = json_kv(&[
            ("attributes", attrs),
            ("indices", Value::from(idx_acc)),
        ]);
        if let Some(mat_id) = material_id
            && let Some(m_idx) = self.mat_idx_map.iter().find(|e| e.0 == mat_id).map(|e| e.1)
        {
            json_set(&mut prim, "material", Value::from(m_idx));
        }
        let m_idx = self.gltf_meshes.len();
        self.gltf_meshes.push(json_kv(&[
            ("name", Value::from(asset.name.as_str())),
            ("primitives", Value::Array(vec![prim])),
        ]));
        self.mesh_cache.push((cache_key, m_idx));
        Some(m_idx)
    }

    #[inline(never)]
    fn export_sibling_list(
        &mut self,
        siblings: &[EntityId],
        parent_reflection: Mat4,
        exportable_yes: &mut Vec<EntityId>,
        exportable_no: &mut Vec<EntityId>,
        visited: &mut Vec<EntityId>,
    ) -> Vec<usize> {
        // Group repeated leaf sibling entities (>= 4 sharing the same MeshId + MaterialId + winding parity)
        // into compact glTF 2.0 `EXT_mesh_gpu_instancing` nodes for single-draw-call rendering.
        let flip_x = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let mut buckets: Vec<(ExportMeshKey, Vec<(EntityId, Transform)>)> = Vec::new();
        let mut non_leaf: Vec<EntityId> = Vec::new();

        for &eid in siblings {
            if visited.contains(&eid)
                || !is_entity_exportable(
                    self.scene,
                    eid,
                    self.children_map,
                    exportable_yes,
                    exportable_no,
                    &mut Vec::new(),
                )
            {
                continue;
            }
            let has_exportable_child = children_of(self.children_map, eid).iter().any(|&cid| {
                is_entity_exportable(
                    self.scene,
                    cid,
                    self.children_map,
                    exportable_yes,
                    exportable_no,
                    &mut Vec::new(),
                )
            });
            let Some(ent) = self.scene.entities.get(&eid) else {
                continue;
            };
            #[cfg(feature = "full-io")]
            let is_animated = self.animated_entities.contains(&eid);
            #[cfg(not(feature = "full-io"))]
            let is_animated = false;
            if !has_exportable_child && !is_animated && let Some(mid) = ent.mesh_id {
                let eff = parent_reflection * ent.transform.to_mat4();
                let det = eff.determinant();
                let neg_det = det.is_finite() && det < 0.0;
                let pos_mat = if neg_det { eff * flip_x } else { eff };
                let tf = if pos_mat.is_finite() && pos_mat.determinant().abs() > 1e-10 {
                    Transform::from_mat4(pos_mat).sanitized()
                } else {
                    ent.transform.sanitized()
                };
                let key = (mid, ent.material_id, neg_det);
                if let Some((_, list)) = buckets.iter_mut().find(|(k, _)| *k == key) {
                    list.push((eid, tf));
                } else {
                    buckets.push((key, vec![(eid, tf)]));
                }
            } else {
                non_leaf.push(eid);
            }
        }

        let mut out_nodes = Vec::new();
        for ((mid, mat_id, neg_det), instances) in buckets {
            if instances.len() >= 4
                && let Some(mesh_idx) = self.pack_mesh(mid, mat_id, neg_det)
            {
                let count = instances.len();
                self.align4();
                let t_off = self.bin.len();
                for (_, tf) in &instances {
                    self.bin.extend_from_slice(bytemuck::bytes_of(&tf.translation.to_array()));
                }
                let t_acc = self.push_bv_accessor(t_off, count * 12, 0, 5126, count, "VEC3", None);

                self.align4();
                let r_off = self.bin.len();
                for (_, tf) in &instances {
                    let q = [tf.rotation.x, tf.rotation.y, tf.rotation.z, tf.rotation.w];
                    self.bin.extend_from_slice(bytemuck::bytes_of(&q));
                }
                let r_acc = self.push_bv_accessor(r_off, count * 16, 0, 5126, count, "VEC4", None);

                self.align4();
                let s_off = self.bin.len();
                for (_, tf) in &instances {
                    self.bin.extend_from_slice(bytemuck::bytes_of(&tf.scale.to_array()));
                }
                let s_acc = self.push_bv_accessor(s_off, count * 12, 0, 5126, count, "VEC3", None);

                let first_name = self
                    .scene
                    .entities
                    .get(&instances[0].0)
                    .map(|e| format!("{}_instanced", e.name))
                    .unwrap_or_else(|| "InstancedGroup".into());
                let node_idx = self.gltf_nodes.len();
                let inst_attrs = json_kv(&[
                    ("TRANSLATION", Value::from(t_acc)),
                    ("ROTATION", Value::from(r_acc)),
                    ("SCALE", Value::from(s_acc)),
                ]);
                let inst_ext = json_kv(&[(
                    "EXT_mesh_gpu_instancing",
                    json_kv(&[("attributes", inst_attrs)]),
                )]);
                self.gltf_nodes.push(json_kv(&[
                    ("name", Value::String(first_name)),
                    ("mesh", Value::from(mesh_idx)),
                    ("extensions", inst_ext),
                ]));
                self.used_gpu_instancing = true;
                out_nodes.push(node_idx);
            } else {
                for (eid, _) in instances {
                    if let Some(ni) = self.export_node_recursive(
                        eid,
                        parent_reflection,
                        exportable_yes,
                        exportable_no,
                        visited,
                    ) {
                        out_nodes.push(ni);
                    }
                }
            }
        }
        for eid in non_leaf {
            if let Some(ni) = self.export_node_recursive(
                eid,
                parent_reflection,
                exportable_yes,
                exportable_no,
                visited,
            ) {
                out_nodes.push(ni);
            }
        }
        out_nodes
    }

    fn export_node_recursive(
        &mut self,
        eid: EntityId,
        parent_reflection: Mat4,
        exportable_yes: &mut Vec<EntityId>,
        exportable_no: &mut Vec<EntityId>,
        visited: &mut Vec<EntityId>,
    ) -> Option<usize> {
        if visited.contains(&eid) {
            return None;
        }
        let ent = self.scene.entities.get(&eid)?;
        visited.push(eid);
        let flip_x = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let raw_local = ent.transform.to_mat4();
        let effective_local = parent_reflection * raw_local;
        let det = effective_local.determinant();
        let neg_det = det.is_finite() && det < 0.0;

        let (local_pos_mat, child_reflection) = if neg_det {
            (effective_local * flip_x, flip_x)
        } else {
            (effective_local, Mat4::IDENTITY)
        };
        let local_tf = if local_pos_mat.is_finite() && local_pos_mat.determinant().abs() > 1e-10 {
            Transform::from_mat4(local_pos_mat).sanitized()
        } else {
            ent.transform.sanitized()
        };

        let mesh_idx = ent
            .mesh_id
            .and_then(|mid| self.pack_mesh(mid, ent.material_id, neg_det));

        // Reserve node index first so parent precedes its children in `nodes`
        let node_idx = self.gltf_nodes.len();
        self.gltf_nodes.push(Value::Null);

        let children = children_of(self.children_map, eid);
        let child_node_indices = if !children.is_empty() {
            self.export_sibling_list(
                children,
                child_reflection,
                exportable_yes,
                exportable_no,
                visited,
            )
        } else {
            Vec::new()
        };

        let mut node_obj = json_kv(&[
            ("name", Value::from(ent.name.as_str())),
            ("translation", json_f32s(&local_tf.translation.to_array())),
            (
                "rotation",
                json_f32s(&[
                    local_tf.rotation.x,
                    local_tf.rotation.y,
                    local_tf.rotation.z,
                    local_tf.rotation.w,
                ]),
            ),
            ("scale", json_f32s(&local_tf.scale.to_array())),
        ]);
        if let Some(m_idx) = mesh_idx {
            json_set(&mut node_obj, "mesh", Value::from(m_idx));
        }
        if !child_node_indices.is_empty() {
            json_set(&mut node_obj, "children", json_usizes(&child_node_indices));
        }
        self.gltf_nodes[node_idx] = node_obj;
        #[cfg(feature = "full-io")]
        self.entity_node_map.push((eid, node_idx));
        visited.pop();
        Some(node_idx)
    }

    /// Pack `scene.animation.tracks` (Translation, Rotation, Scale) into a spec-compliant
    /// glTF 2.0 `animations` clip (`STEP`, `LINEAR`, and zero-tangent Hermite `CUBICSPLINE`).
    #[cfg(feature = "full-io")]
    fn export_animations(&mut self) -> Vec<Value> {
        let mut samplers: Vec<Value> = Vec::new();
        let mut channels: Vec<Value> = Vec::new();

        for track in &self.scene.animation.tracks {
            if track.keyframes.is_empty() {
                continue;
            }
            let (eid, path_str, is_rot) = match track.target {
                TrackTarget::EntityTranslation { entity_id } => (entity_id, "translation", false),
                TrackTarget::EntityRotationEuler { entity_id } => (entity_id, "rotation", true),
                TrackTarget::EntityScale { entity_id } => (entity_id, "scale", false),
                _ => continue,
            };
            let Some(&(_, node_idx)) = self.entity_node_map.iter().find(|&&(id, _)| id == eid) else {
                continue;
            };
            let mut kfs: Vec<&Keyframe> = track
                .keyframes
                .iter()
                .filter(|k| k.time.is_finite() && k.time >= 0.0)
                .collect();
            if kfs.is_empty() {
                continue;
            }
            crate::svg_blueprint::heapsort_by(&mut kfs, |a, b| a.time.total_cmp(&b.time).is_gt());

            let interp = kfs[0].interpolation;
            let interp_str = match interp {
                InterpolationMode::Step => "STEP",
                InterpolationMode::Linear => "LINEAR",
                InterpolationMode::CubicBezier => "CUBICSPLINE",
            };
            let is_cubic = interp == InterpolationMode::CubicBezier;

            // Input SCALAR timestamps accessor (glTF 2.0 requires `min` and `max`)
            self.align4();
            let t_off = self.bin.len();
            let mut t_min = f32::INFINITY;
            let mut t_max = f32::NEG_INFINITY;
            for kf in &kfs {
                let t = kf.time.max(0.0);
                t_min = t_min.min(t);
                t_max = t_max.max(t);
                self.bin.extend_from_slice(bytemuck::bytes_of(&t));
            }
            let in_acc = self.push_bv_accessor(t_off, kfs.len() * 4, 0, 5126, kfs.len(), "SCALAR", None);
            json_set(&mut self.accessors[in_acc], "min", json_f32s(&[t_min]));
            json_set(&mut self.accessors[in_acc], "max", json_f32s(&[t_max]));

            // Output VEC3 / VEC4 accessor (3x elements for CUBICSPLINE: [inTangent=0, value, outTangent=0])
            self.align4();
            let v_off = self.bin.len();
            let out_count = if is_cubic { kfs.len() * 3 } else { kfs.len() };
            let (acc_type, elem_bytes) = if is_rot { ("VEC4", 16usize) } else { ("VEC3", 12usize) };
            let mut prev_q: Option<Quat> = None;
            for kf in &kfs {
                if is_rot {
                    let rx = if kf.value[0].is_finite() { kf.value[0] } else { 0.0 };
                    let ry = if kf.value[1].is_finite() { kf.value[1] } else { 0.0 };
                    let rz = if kf.value[2].is_finite() { kf.value[2] } else { 0.0 };
                    let mut q = Transform::from_euler_deg(Vec3::ZERO, Vec3::new(rx, ry, rz), Vec3::ONE)
                        .rotation
                        .normalize();
                    if let Some(pq) = prev_q
                        && pq.dot(q) < 0.0
                    {
                        q = -q;
                    }
                    prev_q = Some(q);
                    let arr = [q.x, q.y, q.z, q.w];
                    let zero = [0.0f32; 4];
                    if is_cubic {
                        self.bin.extend_from_slice(bytemuck::bytes_of(&zero));
                        self.bin.extend_from_slice(bytemuck::bytes_of(&arr));
                        self.bin.extend_from_slice(bytemuck::bytes_of(&zero));
                    } else {
                        self.bin.extend_from_slice(bytemuck::bytes_of(&arr));
                    }
                } else {
                    let arr = [
                        if kf.value[0].is_finite() { kf.value[0] } else { 0.0 },
                        if kf.value[1].is_finite() { kf.value[1] } else { 0.0 },
                        if kf.value[2].is_finite() { kf.value[2] } else { 0.0 },
                    ];
                    let zero = [0.0f32; 3];
                    if is_cubic {
                        self.bin.extend_from_slice(bytemuck::bytes_of(&zero));
                        self.bin.extend_from_slice(bytemuck::bytes_of(&arr));
                        self.bin.extend_from_slice(bytemuck::bytes_of(&zero));
                    } else {
                        self.bin.extend_from_slice(bytemuck::bytes_of(&arr));
                    }
                }
            }
            let out_acc = self.push_bv_accessor(
                v_off,
                out_count * elem_bytes,
                0,
                5126,
                out_count,
                acc_type,
                None,
            );

            let samp_idx = samplers.len();
            samplers.push(json_kv(&[
                ("input", Value::from(in_acc)),
                ("interpolation", Value::from(interp_str)),
                ("output", Value::from(out_acc)),
            ]));
            channels.push(json_kv(&[
                ("sampler", Value::from(samp_idx)),
                (
                    "target",
                    json_kv(&[
                        ("node", Value::from(node_idx)),
                        ("path", Value::from(path_str)),
                    ]),
                ),
            ]));
        }

        if channels.is_empty() {
            Vec::new()
        } else {
            vec![json_kv(&[
                ("name", Value::from("MainTimeline")),
                ("channels", Value::Array(channels)),
                ("samplers", Value::Array(samplers)),
            ])]
        }
    }
}

/// Exact quantized (position, normal, uv) vertex deduplication for compact indexed glTF export.
/// Uses a zero-HashMap open-addressing FNV-1a index table (O(1) lookup, zero SwissTable bloat).
/// Processes triangles in triplets so any out-of-bounds or degenerate index never misaligns faces.
fn deduplicate_gltf_mesh(mesh: &TriMesh) -> (Vec<Vertex>, Vec<u32>) {
    let q = |v: f32, scale: f64| -> i64 {
        if v.is_finite() {
            (v as f64 * scale).round().clamp(-1e15, 1e15) as i64
        } else {
            0
        }
    };
    let table_cap = (mesh.vertices.len().max(16) * 2).next_power_of_two();
    let mask = table_cap - 1;
    let mut table: Vec<u32> = vec![u32::MAX; table_cap];
    let mut keys: Vec<[i64; 9]> = Vec::with_capacity(mesh.vertices.len());
    let mut out_verts: Vec<Vertex> = Vec::with_capacity(mesh.vertices.len());
    let mut out_indices: Vec<u32> = Vec::with_capacity(mesh.indices.len());
    let v_len = mesh.vertices.len();

    for tri in mesh.indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= v_len || i1 >= v_len || i2 >= v_len || i0 == i1 || i1 == i2 || i2 == i0 {
            continue;
        }
        let mut mapped = [0u32; 3];
        for (slot, old_i) in mapped.iter_mut().zip([i0, i1, i2]) {
            let v = mesh.vertices[old_i];
            let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array();
            let c_u8 = |ch: f32| -> u64 {
                if ch.is_finite() {
                    (ch.clamp(0.0, 1.0) * 255.0).round() as u64
                } else {
                    255
                }
            };
            let packed_col = (c_u8(v.color[0])
                | (c_u8(v.color[1]) << 8)
                | (c_u8(v.color[2]) << 16)
                | (c_u8(v.color[3]) << 24)) as i64;
            let key = [
                q(v.position[0], 1e5),
                q(v.position[1], 1e5),
                q(v.position[2], 1e5),
                q(n[0], 1e3),
                q(n[1], 1e3),
                q(n[2], 1e3),
                q(v.uv[0], 1e6),
                q(v.uv[1], 1e6),
                packed_col,
            ];
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for &word in &key {
                h = (h ^ (word as u64)).wrapping_mul(0x1000_0000_01b3);
            }
            let mut b = (h as usize) & mask;
            loop {
                let entry = table[b];
                if entry == u32::MAX {
                    let idx = out_verts.len() as u32;
                    table[b] = idx;
                    keys.push(key);
                    out_verts.push(v);
                    *slot = idx;
                    break;
                }
                if keys[entry as usize] == key {
                    *slot = entry;
                    break;
                }
                b = (b + 1) & mask;
            }
        }
        if mapped[0] != mapped[1] && mapped[1] != mapped[2] && mapped[2] != mapped[0] {
            out_indices.extend_from_slice(&mapped);
        }
    }
    (out_verts, out_indices)
}

/// Export all visible entities, PBR materials, and embedded textures in `scene` to a self-contained binary glTF 2.0 (`.glb`).
pub fn export_glb(scene: &Scene, path: &Path) -> Result<(), IoError> {
    let glb = export_glb_bytes(scene)?;
    crate::write_file_ensuring_parent(path, &glb)
}

#[cfg(all(test, feature = "full-io"))]
mod anim_export_tests {
    use super::*;
    use bary_geo::PrimitiveSpec;

    #[test]
    fn glb_keyframe_animation_export_roundtrips_cubic_linear_step_and_preserves_animated_nodes() {
        let mut scene = Scene::new_empty("GlbAnimTest");
        let spec = PrimitiveSpec::Cube { size: [0.5, 0.5, 0.5] };
        let mesh_id = scene.add_mesh("SharedCube", spec.build());
        let mut eids = Vec::new();
        for i in 0..5 {
            let id = scene.alloc_entity_id();
            scene.entities.insert(
                id,
                Entity {
                    id,
                    name: format!("Bolt_{i}"),
                    parent: None,
                    transform: Transform::from_translation(Vec3::new(i as f32, 0.0, 0.0)),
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
                    metadata: Value::Null,
                },
            );
            eids.push(id);
        }
        // Animate Bolt_0 while Bolt_1..4 remain static (4 static siblings still compact via EXT_mesh_gpu_instancing!)
        let animated_id = eids[0];
        scene.animation.duration = 2.0;
        scene.animation.add_keyframe(
            TrackTarget::EntityTranslation { entity_id: animated_id },
            Keyframe { time: 0.0, value: [0.0, 0.0, 0.0, 0.0], interpolation: InterpolationMode::CubicBezier },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityTranslation { entity_id: animated_id },
            Keyframe { time: 2.0, value: [4.0, 2.0, 0.0, 0.0], interpolation: InterpolationMode::CubicBezier },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: animated_id },
            Keyframe { time: 0.0, value: [0.0, 0.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: animated_id },
            Keyframe { time: 2.0, value: [0.0, 90.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityScale { entity_id: animated_id },
            Keyframe { time: 0.0, value: [1.0, 1.0, 1.0, 0.0], interpolation: InterpolationMode::Step },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityScale { entity_id: animated_id },
            Keyframe { time: 1.0, value: [2.0, 2.0, 2.0, 0.0], interpolation: InterpolationMode::Step },
        );

        let glb = export_glb_bytes(&scene).expect("export animated glb");
        let parsed = gltf::Gltf::from_slice(&glb).expect("valid glTF 2.0 binary");
        assert_eq!(parsed.animations().count(), 1);
        assert_eq!(parsed.animations().next().unwrap().channels().count(), 3);

        assert!(parsed.extensions_used().any(|e| e == "EXT_mesh_gpu_instancing"));
        // Re-import at t = 1.0s and verify exact CubicSpline midpoint, Linear SLERP 45 deg, and Step scale 2.0
        let mut reimported = Scene::new_empty("AtT1");
        let _imported_ids = import_gltf_bytes_at_time(&mut reimported, &glb, None, Some(1.0)).expect("import at t=1");
        let mesh_entities = reimported.entities.values().filter(|e| e.mesh_id.is_some()).count();
        assert_eq!(mesh_entities, 5);
        let bolt0 = reimported.entities.values().find(|e| e.name == "Bolt_0").unwrap();
        assert!((bolt0.transform.translation.x - 2.0).abs() < 1e-3);
        assert!((bolt0.transform.translation.y - 1.0).abs() < 1e-3);
        assert!((bolt0.transform.euler_deg().y - 45.0).abs() < 0.25);
        assert!((bolt0.transform.scale.x - 2.0).abs() < 1e-3);
    }

    #[test]
    fn glb_color0_vertex_colors_roundtrip_and_preserve_color_seams() {
        let mut scene = Scene::new_empty("Color0Roundtrip");
        // Two triangles sharing an edge along x=0, left red, right blue (must NOT collapse shared edge vertices!)
        let mk = |x: f32, y: f32, col: [f32; 4]| {
            let mut v = Vertex::new(Vec3::new(x, y, 0.0), Vec3::Z, Vec2::ZERO);
            v.color = col;
            v
        };
        let red = [1.0, 0.0, 0.0, 1.0];
        let blue = [0.0, 0.2, 1.0, 0.5];
        let verts = vec![
            mk(-1.0, 0.0, red),
            mk(0.0, 0.0, red),
            mk(0.0, 1.0, red),
            mk(0.0, 0.0, blue),
            mk(1.0, 0.0, blue),
            mk(0.0, 1.0, blue),
        ];
        let mesh_id = scene.add_mesh("ColorSeam", TriMesh::from_parts(verts, vec![0, 1, 2, 3, 4, 5]));
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: "colored_mesh".into(),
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
                metadata: Value::Null,
            },
        );

        let glb = export_glb_bytes(&scene).expect("export COLOR_0 glb");
        let parsed = gltf::Gltf::from_slice(&glb).expect("valid glb");
        let prim = parsed.meshes().next().unwrap().primitives().next().unwrap();
        let col_acc = prim.get(&gltf::Semantic::Colors(0)).expect("COLOR_0 attribute exported");
        assert_eq!(col_acc.data_type(), gltf::accessor::DataType::U8);
        assert!(col_acc.normalized());
        assert_eq!(col_acc.count(), 6);

        let mut back = Scene::new_empty("Back");
        import_gltf_bytes(&mut back, &glb, None).expect("reimport COLOR_0 glb");
        let imported_mesh = back.meshes.values().next().unwrap();
        assert_eq!(imported_mesh.mesh.vertices.len(), 6);
        assert!(imported_mesh.mesh.vertices.iter().any(|v| v.color[0] > 0.95 && v.color[2] < 0.05));
        assert!(
            imported_mesh
                .mesh
                .vertices
                .iter()
                .any(|v| v.color[2] > 0.95 && (v.color[3] - 0.5).abs() < 0.02)
        );
    }

    #[test]
    fn glb_morph_targets_static_node_override_sparse_and_animated_weights() {
        // Build a valid GLB with:
        // - 1 triangle mesh (3 verts) with POSITION + NORMAL
        // - 2 morph targets:
        //   Target 0: dense POSITION (+0,+2,0) & NORMAL (+1,0,0) deltas on all 3 verts
        //   Target 1: sparse POSITION delta (+0,0,+4) on vertex 2 only (no base bufferView!)
        // - mesh.weights = [0.5, 0.0]
        // - Node 0 ("AnimatedMorph") inherits mesh.weights and has LINEAR animation [0,0] -> [1,0.5] over 0..1s
        // - Node 1 ("OverrideMorph") overrides node.weights = [0.0, 1.0] (must NOT collide in mesh cache!)
        let mut bin: Vec<u8> = Vec::new();
        let push_f32s = |buf: &mut Vec<u8>, vals: &[f32]| -> (usize, usize) {
            while !buf.len().is_multiple_of(4) {
                buf.push(0);
            }
            let off = buf.len();
            for &v in vals {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            (off, buf.len() - off)
        };
        let push_u16s = |buf: &mut Vec<u8>, vals: &[u16]| -> (usize, usize) {
            while !buf.len().is_multiple_of(4) {
                buf.push(0);
            }
            let off = buf.len();
            for &v in vals {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            (off, buf.len() - off)
        };

        let (pos_off, pos_len) = push_f32s(&mut bin, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        let (nrm_off, nrm_len) = push_f32s(&mut bin, &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0]);
        let (idx_off, idx_len) = push_u16s(&mut bin, &[0, 1, 2]);
        let (t0p_off, t0p_len) = push_f32s(&mut bin, &[0.0, 2.0, 0.0, 0.0, 2.0, 0.0, 0.0, 2.0, 0.0]);
        let (t0n_off, t0n_len) = push_f32s(&mut bin, &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let (sp_idx_off, sp_idx_len) = push_u16s(&mut bin, &[2]);
        let (sp_val_off, sp_val_len) = push_f32s(&mut bin, &[0.0, 0.0, 4.0]);
        let (time_off, time_len) = push_f32s(&mut bin, &[0.0, 1.0]);
        let (w_off, w_len) = push_f32s(&mut bin, &[0.0, 0.0, 1.0, 0.5]);
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }

        let gltf_json = json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0, 1] }],
            "nodes": [
                { "name": "AnimatedMorph", "mesh": 0 },
                { "name": "OverrideMorph", "mesh": 0, "weights": [0.0, 1.0], "translation": [5.0, 0.0, 0.0] }
            ],
            "meshes": [{
                "name": "MorphTri",
                "weights": [0.5, 0.0],
                "primitives": [{
                    "attributes": { "POSITION": 0, "NORMAL": 1 },
                    "indices": 2,
                    "targets": [
                        { "POSITION": 3, "NORMAL": 4 },
                        { "POSITION": 5 }
                    ]
                }]
            }],
            "animations": [{
                "name": "MorphPulse",
                "samplers": [{ "input": 6, "output": 7, "interpolation": "LINEAR" }],
                "channels": [{ "sampler": 0, "target": { "node": 0, "path": "weights" } }]
            }],
            "buffers": [{ "byteLength": bin.len() }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len },
                { "buffer": 0, "byteOffset": nrm_off, "byteLength": nrm_len },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len },
                { "buffer": 0, "byteOffset": t0p_off, "byteLength": t0p_len },
                { "buffer": 0, "byteOffset": t0n_off, "byteLength": t0n_len },
                { "buffer": 0, "byteOffset": sp_idx_off, "byteLength": sp_idx_len },
                { "buffer": 0, "byteOffset": sp_val_off, "byteLength": sp_val_len },
                { "buffer": 0, "byteOffset": time_off, "byteLength": time_len },
                { "buffer": 0, "byteOffset": w_off, "byteLength": w_len }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] },
                { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 2, "componentType": 5123, "count": 3, "type": "SCALAR" },
                { "bufferView": 3, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 4, "componentType": 5126, "count": 3, "type": "VEC3" },
                {
                    "componentType": 5126, "count": 3, "type": "VEC3",
                    "sparse": {
                        "count": 1,
                        "indices": { "bufferView": 5, "componentType": 5123 },
                        "values": { "bufferView": 6 }
                    }
                },
                { "bufferView": 7, "componentType": 5126, "count": 2, "type": "SCALAR", "min": [0.0], "max": [1.0] },
                { "bufferView": 8, "componentType": 5126, "count": 4, "type": "SCALAR" }
            ]
        });

        let mut json_bytes = serde_json::to_vec(&gltf_json).unwrap();
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut glb = Vec::with_capacity(total_len);
        glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total_len as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        glb.extend_from_slice(&bin);

        // Evaluate at t = 0.5 s -> AnimatedMorph weights = [0.5, 0.25]; OverrideMorph weights = [0.0, 1.0]
        let mut scene = Scene::new_empty("MorphEvalHalf");
        import_gltf_bytes_at_time(&mut scene, &glb, None, Some(0.5)).expect("import morphed glb");

        let anim_ent = scene.entities.values().find(|e| e.name == "AnimatedMorph").unwrap();
        let over_ent = scene.entities.values().find(|e| e.name == "OverrideMorph").unwrap();
        assert_ne!(
            anim_ent.mesh_id, over_ent.mesh_id,
            "nodes with distinct morph weights must isolate cached MeshIds"
        );

        let anim_mesh = &scene.meshes[&anim_ent.mesh_id.unwrap()].mesh;
        // Vertex 2 base=(0,1,0) + 0.5*(0,2,0) + 0.25*(0,0,4) = (0, 2.0, 1.0)
        let v2 = anim_mesh.vertices[2];
        assert!((v2.position[1] - 2.0).abs() < 1e-4, "expected y=2.0, got {:?}", v2.position);
        assert!((v2.position[2] - 1.0).abs() < 1e-4, "expected z=1.0, got {:?}", v2.position);
        // Normal base=(0,0,1) + 0.5*(1,0,0) normalized -> (0.4472, 0, 0.8944)
        assert!((v2.normal[0] - 0.4472).abs() < 1e-3 && (v2.normal[2] - 0.8944).abs() < 1e-3);

        let over_mesh = &scene.meshes[&over_ent.mesh_id.unwrap()].mesh;
        // Vertex 2 base=(0,1,0) + 0.0*(0,2,0) + 1.0*(0,0,4) = (0, 1.0, 4.0)
        let ov2 = over_mesh.vertices[2];
        assert!((ov2.position[1] - 1.0).abs() < 1e-4, "override y must stay 1.0, got {:?}", ov2.position);
        assert!((ov2.position[2] - 4.0).abs() < 1e-4, "override z must be 4.0, got {:?}", ov2.position);
    }

    #[test]
    fn glb_occlusion_texture_packed_orm_and_separate_strength_roundtrip() {
        // 1. Separate occlusionTexture (R=55) + strength=0.5 + separate MR texture (G=180, B=220)
        //    Expected packed ORM R = round(255 + 0.5*(55 - 255)) = 155, G=180, B=220
        let occ_png = crate::png_enc::encode_rgba8_png(2, 2, &[55, 55, 55, 255].repeat(4)).unwrap();
        let mr_png = crate::png_enc::encode_rgba8_png(2, 2, &[0, 180, 220, 255].repeat(4)).unwrap();

        let mut bin = Vec::new();
        let mut push_view = |data: &[u8]| -> (usize, usize) {
            let off = bin.len();
            bin.extend_from_slice(data);
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            (off, data.len())
        };
        let pos: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let pos_bytes: Vec<u8> = pos.iter().flat_map(|v| v.to_le_bytes()).collect();
        let (p_off, p_len) = push_view(&pos_bytes);
        let (o_off, o_len) = push_view(&occ_png);
        let (m_off, m_len) = push_view(&mr_png);

        let gltf = json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "OrmTri", "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "material": 0 }] }],
            "materials": [{
                "name": "SeparateOccMR",
                "pbrMetallicRoughness": { "metallicRoughnessTexture": { "index": 1 } },
                "occlusionTexture": { "index": 0, "strength": 0.5 }
            }],
            "textures": [{ "source": 0 }, { "source": 1 }],
            "images": [
                { "bufferView": 1, "mimeType": "image/png" },
                { "bufferView": 2, "mimeType": "image/png" }
            ],
            "accessors": [{
                "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": p_off, "byteLength": p_len },
                { "buffer": 0, "byteOffset": o_off, "byteLength": o_len },
                { "buffer": 0, "byteOffset": m_off, "byteLength": m_len }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let mut json_bytes = serde_json::to_vec(&gltf).unwrap();
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut glb = Vec::with_capacity(total);
        glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        glb.extend_from_slice(&bin);

        let mut scene = Scene::new_empty("OrmImport");
        let ids = import_gltf_bytes(&mut scene, &glb, None).expect("import separate occ+mr glb");
        let mid = scene.entities[&ids[0]].material_id.unwrap();
        let orm_tid = scene.materials[&mid].metallic_roughness_texture.expect("packed ORM");
        let orm = &scene.textures[&orm_tid];
        assert_eq!((orm.pixels[0], orm.pixels[1], orm.pixels[2]), (155, 180, 220));

        // 2. Re-export to GLB -> must emit occlusionTexture referencing the packed ORM texture!
        let exported = export_glb_bytes(&scene).expect("export ORM glb");
        let jlen = u32::from_le_bytes(exported[12..16].try_into().unwrap()) as usize;
        let exp_json: serde_json::Value = serde_json::from_slice(&exported[20..20 + jlen]).unwrap();
        assert!(
            exp_json["materials"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["name"] == "SeparateOccMR" && m.get("occlusionTexture").is_some()),
            "exported packed-ORM material must emit occlusionTexture"
        );
    }

    #[test]
    fn glb_khr_materials_pbr_specular_glossiness_scalar_and_textured_conversion() {
        let mut bin: Vec<u8> = Vec::new();
        let mut push_view = |bytes: &[u8]| -> (usize, usize) {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let off = bin.len();
            bin.extend_from_slice(bytes);
            (off, bytes.len())
        };
        let pos: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut pos_bytes = Vec::with_capacity(36);
        for v in pos {
            pos_bytes.extend_from_slice(&v.to_le_bytes());
        }
        let (p_off, p_len) = push_view(&pos_bytes);

        let diff_png = crate::png_enc::encode_rgba8_png(2, 1, &[230, 30, 30, 255, 0, 0, 0, 255]).unwrap();
        let sg_png = crate::png_enc::encode_rgba8_png(2, 1, &[56, 56, 56, 64, 245, 245, 245, 235]).unwrap();
        let (d_off, d_len) = push_view(&diff_png);
        let (s_off, s_len) = push_view(&sg_png);

        let gltf = json!({
            "asset": { "version": "2.0" },
            "extensionsUsed": ["KHR_materials_pbrSpecularGlossiness"],
            "scene": 0,
            "scenes": [{ "nodes": [0, 1, 2] }],
            "nodes": [
                { "name": "GoldTri", "mesh": 0 },
                { "name": "RedPlasticTri", "mesh": 1 },
                { "name": "SplitTexTri", "mesh": 2 }
            ],
            "meshes": [
                { "primitives": [{ "attributes": { "POSITION": 0 }, "material": 0 }] },
                { "primitives": [{ "attributes": { "POSITION": 0 }, "material": 1 }] },
                { "primitives": [{ "attributes": { "POSITION": 0 }, "material": 2 }] }
            ],
            "materials": [
                {
                    "name": "SpecGold",
                    "extensions": {
                        "KHR_materials_pbrSpecularGlossiness": {
                            "diffuseFactor": [0.0, 0.0, 0.0, 1.0],
                            "specularFactor": [1.0, 0.78, 0.34],
                            "glossinessFactor": 0.85
                        }
                    }
                },
                {
                    "name": "SpecPlastic",
                    "extensions": {
                        "KHR_materials_pbrSpecularGlossiness": {
                            "diffuseFactor": [0.8, 0.05, 0.05, 1.0],
                            "specularFactor": [0.04, 0.04, 0.04],
                            "glossinessFactor": 0.30
                        }
                    }
                },
                {
                    "name": "SpecTextured",
                    "extensions": {
                        "KHR_materials_pbrSpecularGlossiness": {
                            "diffuseTexture": { "index": 0 },
                            "specularGlossinessTexture": { "index": 1 },
                            "glossinessFactor": 1.0
                        }
                    }
                }
            ],
            "textures": [{ "source": 0 }, { "source": 1 }],
            "images": [
                { "bufferView": 1, "mimeType": "image/png" },
                { "bufferView": 2, "mimeType": "image/png" }
            ],
            "accessors": [{
                "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": p_off, "byteLength": p_len },
                { "buffer": 0, "byteOffset": d_off, "byteLength": d_len },
                { "buffer": 0, "byteOffset": s_off, "byteLength": s_len }
            ],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let mut json_bytes = serde_json::to_vec(&gltf).unwrap();
        while !json_bytes.len().is_multiple_of(4) {
            json_bytes.push(b' ');
        }
        let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
        let mut glb = Vec::with_capacity(total);
        glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        glb.extend_from_slice(&json_bytes);
        glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        glb.extend_from_slice(&bin);

        let mut scene = Scene::new_empty("SpecGlossTest");
        let ids = import_gltf_bytes(&mut scene, &glb, None).expect("import KHR_materials_pbrSpecularGlossiness");
        assert_eq!(ids.len(), 3);

        let gold = &scene.materials[&scene.entities[&ids[0]].material_id.unwrap()];
        assert!(gold.metallic > 0.95, "gold must convert to metallic, got {}", gold.metallic);
        assert!((gold.roughness - 0.15).abs() < 0.02);
        assert!(gold.base_color[0] > 0.95 && gold.base_color[2] < 0.68);

        let plastic = &scene.materials[&scene.entities[&ids[1]].material_id.unwrap()];
        assert!(plastic.metallic < 0.05, "red plastic must stay dielectric, got {}", plastic.metallic);
        assert!((plastic.roughness - 0.70).abs() < 0.02);
        assert!(plastic.base_color[0] > 0.85 && plastic.base_color[1] < 0.35);

        let tex_mat = &scene.materials[&scene.entities[&ids[2]].material_id.unwrap()];
        let alb = &scene.textures[&tex_mat.albedo_texture.expect("synthesized albedo")];
        let mr = &scene.textures[&tex_mat.metallic_roughness_texture.expect("synthesized MR")];
        assert!(mr.pixels[2] < 25 && mr.pixels[1] > 160 && alb.pixels[0] > 200 && alb.pixels[1] < 60);
        assert!(mr.pixels[6] > 235 && mr.pixels[5] < 35 && alb.pixels[4] > 220 && alb.pixels[6] > 220);
    }

    #[test]
    fn glb_subsurface_scattering_roundtrips_extras_and_khr_extension() {
        use bary_geo::PrimitiveSpec;
        use bary_math::Transform;
        use bary_scene::{MaterialId, PbrMaterial, Scene};

        // 1. Export -> re-import lossless round-trip via `extras.bary` (linear RGB on wire)
        let mut src = Scene::new_empty("GlbSssRoundtrip");
        let mut jade = PbrMaterial::default_clay(MaterialId(0), "ImperialJade");
        jade.base_color = [0.22, 0.72, 0.42, 1.0];
        jade.roughness = 0.24;
        jade.subsurface = 0.82;
        jade.subsurface_color = [0.30, 0.90, 0.48];
        jade.subsurface_radius = [0.35, 1.0, 0.42];
        let jid = src.add_material(jade);
        src.create_primitive_entity(
            "JadeBlock",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::IDENTITY,
            Some(jid),
            vec![],
        );

        let glb = export_glb_bytes(&src).expect("export GLB with subsurface");
        let mut dst = Scene::new_empty("GlbSssRestored");
        let ids = import_gltf_bytes(&mut dst, &glb, None).expect("reimport GLB");
        assert_eq!(ids.len(), 1);
        let r_mat = &dst.materials[&dst.entities[&ids[0]].material_id.unwrap()];
        assert!((r_mat.subsurface - 0.82).abs() < 1e-3);
        assert!((r_mat.subsurface_color[0] - 0.30).abs() < 0.01);
        assert!((r_mat.subsurface_color[1] - 0.90).abs() < 0.01);
        assert!((r_mat.subsurface_color[2] - 0.48).abs() < 0.01);
        assert!((r_mat.subsurface_radius[0] - 0.35).abs() < 1e-3);
        assert!((r_mat.subsurface_radius[1] - 1.0).abs() < 1e-3);
        assert!((r_mat.subsurface_radius[2] - 0.42).abs() < 1e-3);

        // 2. External glTF carrying `KHR_materials_subsurface` extension imports cleanly too
        let mut bin = Vec::new();
        for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
        let gltf = json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "name": "WaxTri", "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "material": 0 }] }],
            "materials": [{
                "name": "KhrWax",
                "extensions": {
                    "KHR_materials_subsurface": {
                        "subsurfaceFactor": 0.65,
                        "subsurfaceColor": [0.81, 0.45, 0.18],
                        "subsurfaceRadius": [1.1, 0.45, 0.2]
                    }
                }
            }],
            "accessors": [{
                "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
                "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 0.0]
            }],
            "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": bin.len() }],
            "buffers": [{ "byteLength": bin.len() }]
        });
        let mut jb = serde_json::to_vec(&gltf).unwrap();
        while !jb.len().is_multiple_of(4) {
            jb.push(b' ');
        }
        let total = 12 + 8 + jb.len() + 8 + bin.len();
        let mut khr_glb = Vec::with_capacity(total);
        khr_glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
        khr_glb.extend_from_slice(&2u32.to_le_bytes());
        khr_glb.extend_from_slice(&(total as u32).to_le_bytes());
        khr_glb.extend_from_slice(&(jb.len() as u32).to_le_bytes());
        khr_glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
        khr_glb.extend_from_slice(&jb);
        khr_glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        khr_glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        khr_glb.extend_from_slice(&bin);

        let mut ext_scene = Scene::new_empty("KhrSssImport");
        let ext_ids = import_gltf_bytes(&mut ext_scene, &khr_glb, None).expect("import KHR_materials_subsurface");
        let wax = &ext_scene.materials[&ext_scene.entities[&ext_ids[0]].material_id.unwrap()];
        assert!((wax.subsurface - 0.65).abs() < 1e-3);
        assert!(wax.subsurface_color[0] > wax.subsurface_color[2]);
        assert!((wax.subsurface_radius[0] - 1.1).abs() < 1e-3);
    }
}
