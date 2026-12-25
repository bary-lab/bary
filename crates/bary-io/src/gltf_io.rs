//! Hardened glTF 2.0 (`.glb` & `.gltf`) Importer and Exporter.
//!
//! Production conformance features:
//! - Exact negative-scale determinant handling (`M = (M * F) * F`), preserving outward CCW winding & normals across nested hierarchies on both import and export.
//! - Full bounds-checked `accessor.sparse` patching (both WITH and WITHOUT base `bufferView`).
//! - Round-trip PBR material conformance: `doubleSided`, `alphaMode` (`OPAQUE`/`MASK`/`BLEND`), `alphaCutoff`,
//!   `KHR_materials_emissive_strength`, `KHR_materials_transmission`, and `KHR_materials_ior`.
//! - Zero-panic defensive GLB/glTF framing, offset/overflow, and allocation-cap validation.

use crate::IoError;
use base64::Engine as _;
use bary_geo::{TriMesh, Vertex};
use bary_math::{Mat4, Transform, Vec2, Vec3};
use bary_scene::{
    AlphaMode, Entity, EntityId, MaterialId, PbrMaterial, Scene, TextureData, TextureId,
};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

const MAX_ACCESSOR_ELEMENTS: usize = 10_000_000;
const MAX_BUFFER_BYTES: usize = 256 * 1024 * 1024;
const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

/// Import a glTF 2.0 (`.glb` or `.gltf`) asset from disk into `scene`.
pub fn import_gltf(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    let bytes = std::fs::read(path)?;
    import_gltf_bytes(scene, &bytes, path.parent())
}

/// Import a glTF 2.0 (`.glb` or `.gltf`) asset directly from memory bytes with strict bounds validation.
/// Guaranteed zero panics on truncated, corrupted, or adversarial inputs.
pub fn import_gltf_bytes(
    scene: &mut Scene,
    bytes: &[u8],
    base_dir: Option<&Path>,
) -> Result<Vec<EntityId>, IoError> {
    if bytes.is_empty() {
        return Err(IoError::Gltf("empty glTF/GLB input".into()));
    }

    // 1. Pre-validate GLB / JSON container framing & extract raw root JSON for extension parsing
    let root_json = prevalidate_and_extract_json(bytes)?;
    prevalidate_json_limits(&root_json)?;

    // 2. Parse glTF structure via `gltf::Gltf::from_slice`
    let gltf_doc = gltf::Gltf::from_slice(bytes).map_err(|e| IoError::Gltf(e.to_string()))?;

    // 3. Load buffer payloads safely
    let buffers = load_buffers(&gltf_doc, base_dir)?;

    // 4. Load images safely (embedded bufferViews, data URIs, or external relative files)
    let mut img_map: HashMap<usize, TextureId> = HashMap::new();
    for img in gltf_doc.images() {
        if let Ok(rgba_tex) = load_image_safe(&img, &buffers, base_dir) {
            let tex_id = scene.add_texture(rgba_tex);
            img_map.insert(img.index(), tex_id);
        }
    }

    // 5. Import materials including alphaMode, alphaCutoff, doubleSided & KHR_* extensions
    let raw_materials = root_json.get("materials").and_then(|v| v.as_array());
    let mut mat_map: HashMap<usize, MaterialId> = HashMap::new();
    for mat in gltf_doc.materials() {
        let pbr = mat.pbr_metallic_roughness();
        let albedo_texture = pbr
            .base_color_texture()
            .and_then(|info| img_map.get(&info.texture().source().index()).copied());
        let normal_texture = mat
            .normal_texture()
            .and_then(|info| img_map.get(&info.texture().source().index()).copied());
        let mr_texture = pbr
            .metallic_roughness_texture()
            .and_then(|info| img_map.get(&info.texture().source().index()).copied());

        let emissive = mat.emissive_factor();
        let mut emissive_strength = if emissive[0] > 0.0 || emissive[1] > 0.0 || emissive[2] > 0.0 {
            1.0
        } else {
            0.0
        };
        let mut ior = 1.5f32;
        let mut transmission = 0.0f32;

        // Parse KHR_materials_emissive_strength, KHR_materials_transmission, KHR_materials_ior
        if let Some(mat_idx) = mat.index()
            && let Some(raw_mat) = raw_materials.and_then(|arr| arr.get(mat_idx))
            && let Some(exts) = raw_mat.get("extensions").and_then(|v| v.as_object())
        {
            if let Some(es) = exts
                .get("KHR_materials_emissive_strength")
                .and_then(|e| e.get("emissiveStrength"))
                .and_then(|v| v.as_f64())
                && es.is_finite()
                && es >= 0.0
            {
                emissive_strength = es as f32;
            }
            if let Some(tf) = exts
                .get("KHR_materials_transmission")
                .and_then(|e| e.get("transmissionFactor"))
                .and_then(|v| v.as_f64())
                && tf.is_finite()
            {
                transmission = (tf as f32).clamp(0.0, 1.0);
            }
            if let Some(v_ior) = exts
                .get("KHR_materials_ior")
                .and_then(|e| e.get("ior"))
                .and_then(|v| v.as_f64())
                && v_ior.is_finite()
                && v_ior >= 1.0
            {
                ior = (v_ior as f32).clamp(1.0, 4.0);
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

        let base_c = pbr.base_color_factor();
        let sanitize_c = |v: f32, def: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { def };

        let pbr_mat = PbrMaterial {
            id: MaterialId(0),
            name: mat
                .name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("GltfMaterial_{}", mat.index().unwrap_or(0))),
            base_color: [
                sanitize_c(base_c[0], 1.0),
                sanitize_c(base_c[1], 1.0),
                sanitize_c(base_c[2], 1.0),
                sanitize_c(base_c[3], 1.0),
            ],
            metallic: sanitize_c(pbr.metallic_factor(), 0.0),
            roughness: if pbr.roughness_factor().is_finite() {
                pbr.roughness_factor().clamp(0.02, 1.0)
            } else {
                0.5
            },
            emissive: [
                sanitize_c(emissive[0], 0.0),
                sanitize_c(emissive[1], 0.0),
                sanitize_c(emissive[2], 0.0),
            ],
            emissive_strength,
            ior,
            transmission,
            clearcoat: 0.0,
            clearcoat_roughness: 0.1,
            alpha_mode,
            alpha_cutoff,
            double_sided: mat.double_sided(),
            albedo_texture,
            normal_texture,
            metallic_roughness_texture: mr_texture,
            emissive_texture: None,
            shader_graph: None,
            ..PbrMaterial::default_clay(MaterialId(0), "")
        };
        let mid = scene.add_material(pbr_mat);
        if let Some(idx) = mat.index() {
            mat_map.insert(idx, mid);
        }
    }

    let default_mat = scene.materials.keys().next().copied();
    let mut created = Vec::new();
    let mut visited_nodes: BTreeSet<usize> = BTreeSet::new();

    for gltf_scene in gltf_doc.scenes() {
        for node in gltf_scene.nodes() {
            import_node(
                scene,
                &node,
                None,
                Mat4::IDENTITY,
                &buffers,
                &mat_map,
                default_mat,
                &mut visited_nodes,
                &mut created,
            )?;
        }
    }

    scene.bump_version();
    Ok(created)
}

fn prevalidate_and_extract_json(bytes: &[u8]) -> Result<Value, IoError> {
    if bytes.len() >= 4 && u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == GLB_MAGIC
    {
        if bytes.len() < 20 {
            return Err(IoError::Gltf("truncated GLB header".into()));
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version != 2 {
            return Err(IoError::Gltf(format!("unsupported GLB version {version}")));
        }
        let total_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if total_len < 20 || total_len > bytes.len() {
            return Err(IoError::Gltf(format!(
                "invalid GLB declared length {total_len} (actual {})",
                bytes.len()
            )));
        }
        let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        let json_type = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        if json_type != CHUNK_JSON {
            return Err(IoError::Gltf("first GLB chunk is not JSON".into()));
        }
        let json_end = 20usize
            .checked_add(json_len)
            .ok_or_else(|| IoError::Gltf("GLB JSON chunk length overflow".into()))?;
        if json_end > total_len {
            return Err(IoError::Gltf("GLB JSON chunk exceeds container length".into()));
        }
        // Validate optional BIN chunk framing if present
        if json_end < total_len {
            if json_end + 8 > total_len {
                return Err(IoError::Gltf("truncated GLB BIN chunk header".into()));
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
                return Err(IoError::Gltf("second GLB chunk is not BIN".into()));
            }
            let bin_end = (json_end + 8)
                .checked_add(bin_len)
                .ok_or_else(|| IoError::Gltf("GLB BIN chunk length overflow".into()))?;
            if bin_end > total_len {
                return Err(IoError::Gltf("GLB BIN chunk exceeds container length".into()));
            }
        }
        let root: Value = serde_json::from_slice(&bytes[20..json_end])
            .map_err(|e| IoError::Gltf(format!("invalid GLB JSON chunk: {e}")))?;
        Ok(root)
    } else {
        let root: Value = serde_json::from_slice(bytes)
            .map_err(|e| IoError::Gltf(format!("invalid glTF JSON: {e}")))?;
        if !root.is_object() {
            return Err(IoError::Gltf("glTF root must be a JSON object".into()));
        }
        Ok(root)
    }
}

fn prevalidate_json_limits(root: &Value) -> Result<(), IoError> {
    if let Some(buffers) = root.get("buffers").and_then(|v| v.as_array()) {
        for (i, b) in buffers.iter().enumerate() {
            let blen = b
                .get("byteLength")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            if blen > MAX_BUFFER_BYTES {
                return Err(IoError::Gltf(format!(
                    "buffer[{i}] byteLength {blen} exceeds safety limit"
                )));
            }
        }
    }
    if let Some(accessors) = root.get("accessors").and_then(|v| v.as_array()) {
        for (i, a) in accessors.iter().enumerate() {
            let count = a.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            if count > MAX_ACCESSOR_ELEMENTS {
                return Err(IoError::Gltf(format!(
                    "accessor[{i}] count {count} exceeds safety limit"
                )));
            }
            if let Some(sparse) = a.get("sparse") {
                let scount = sparse.get("count").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                if scount > count {
                    return Err(IoError::Gltf(format!(
                        "accessor[{i}].sparse.count ({scount}) > accessor.count ({count})"
                    )));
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
                .ok_or_else(|| IoError::Gltf("GLB missing BIN chunk for buffer 0".into()))?,
            gltf::buffer::Source::Uri(uri) => {
                if let Some(b64) = extract_base64_data_uri(uri) {
                    base64::engine::general_purpose::STANDARD
                        .decode(b64)
                        .map_err(|e| IoError::Gltf(format!("invalid base64 buffer URI: {e}")))?
                } else if let Some(dir) = base_dir {
                    if uri.contains("..") || Path::new(uri).is_absolute() {
                        return Err(IoError::Gltf(format!("unsafe buffer URI '{uri}'")));
                    }
                    let full = dir.join(uri);
                    std::fs::read(&full)
                        .map_err(|e| IoError::Gltf(format!("failed reading buffer '{uri}': {e}")))?
                } else {
                    return Err(IoError::Gltf(format!(
                        "external buffer URI '{uri}' cannot be resolved without base directory"
                    )));
                }
            }
        };
        if data.len() > MAX_BUFFER_BYTES {
            return Err(IoError::Gltf("decoded buffer exceeds safety limit".into()));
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
) -> Result<TextureData, IoError> {
    let raw_bytes: Vec<u8> = match img.source() {
        gltf::image::Source::View { view, .. } => {
            let buf = buffers
                .get(view.buffer().index())
                .ok_or_else(|| IoError::Gltf("image buffer index out of bounds".into()))?;
            let start = view.offset();
            let end = start
                .checked_add(view.length())
                .ok_or_else(|| IoError::Gltf("image bufferView offset overflow".into()))?;
            if end > buf.len() {
                return Err(IoError::Gltf("image bufferView out of bounds".into()));
            }
            buf[start..end].to_vec()
        }
        gltf::image::Source::Uri { uri, .. } => {
            if let Some(b64) = extract_base64_data_uri(uri) {
                base64::engine::general_purpose::STANDARD
                    .decode(b64)
                    .map_err(|e| IoError::Gltf(format!("bad image base64: {e}")))?
            } else if let Some(dir) = base_dir {
                if uri.contains("..") || Path::new(uri).is_absolute() {
                    return Err(IoError::Gltf(format!("unsafe image URI '{uri}'")));
                }
                std::fs::read(dir.join(uri))
                    .map_err(|e| IoError::Gltf(format!("image read error: {e}")))?
            } else {
                return Err(IoError::Gltf("external image URI unavailable".into()));
            }
        }
    };

    let dyn_img = image::load_from_memory(&raw_bytes)
        .map_err(|e| IoError::Gltf(format!("image decode failed: {e}")))?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err(IoError::Gltf("invalid image dimensions".into()));
    }
    Ok(TextureData {
        id: TextureId(0),
        name: img
            .name()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("GltfTexture_{}", img.index())),
        width: w,
        height: h,
        srgb: true,
        pixels: rgba.into_raw(),
        generation: 1,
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

#[allow(clippy::too_many_arguments)]
fn import_node(
    scene: &mut Scene,
    node: &gltf::Node,
    parent: Option<EntityId>,
    parent_reflection: Mat4,
    buffers: &[Vec<u8>],
    mat_map: &HashMap<usize, MaterialId>,
    default_mat: Option<MaterialId>,
    visited_nodes: &mut BTreeSet<usize>,
    created: &mut Vec<EntityId>,
) -> Result<(), IoError> {
    // Guard against cyclic node graphs in malformed glTF files
    if !visited_nodes.insert(node.index()) {
        return Err(IoError::Gltf(format!(
            "cycle detected in glTF node hierarchy at node {}",
            node.index()
        )));
    }

    let raw_local = Mat4::from_cols_array_2d(&node.transform().matrix());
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

    let mut this_entity_id: Option<EntityId> = None;

    if let Some(mesh) = node.mesh() {
        let primitives: Vec<_> = mesh.primitives().collect();
        for (pidx, prim) in primitives.iter().enumerate() {
            let Some(pos_acc) = prim.get(&gltf::Semantic::Positions) else {
                continue;
            };
            let positions = read_accessor_vecn::<3>(
                &pos_acc,
                buffers,
                gltf::accessor::Dimensions::Vec3,
            )?;
            if positions.is_empty() {
                continue;
            }
            let (normals, had_normals) = if let Some(n_acc) = prim.get(&gltf::Semantic::Normals) {
                let n = read_accessor_vecn::<3>(&n_acc, buffers, gltf::accessor::Dimensions::Vec3)?;
                (n, true)
            } else {
                (vec![[0.0, 1.0, 0.0]; positions.len()], false)
            };
            let uvs = if let Some(uv_acc) = prim.get(&gltf::Semantic::TexCoords(0)) {
                read_accessor_vecn::<2>(&uv_acc, buffers, gltf::accessor::Dimensions::Vec2)?
            } else {
                vec![[0.0, 0.0]; positions.len()]
            };
            let indices: Vec<u32> = if let Some(idx_acc) = prim.indices() {
                read_accessor_indices_u32(&idx_acc, buffers)?
            } else {
                (0..positions.len() as u32).collect()
            };

            // Validate index bounds cleanly before constructing mesh
            let v_count = positions.len() as u32;
            let safe_indices: Vec<u32> = indices
                .chunks_exact(3)
                .filter(|t| t[0] < v_count && t[1] < v_count && t[2] < v_count)
                .flatten()
                .copied()
                .collect();

            let vertices: Vec<Vertex> = (0..positions.len())
                .map(|i| {
                    Vertex::new(
                        Vec3::from_array(positions[i]),
                        Vec3::from_array(normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0])),
                        Vec2::from_array(uvs.get(i).copied().unwrap_or([0.0, 0.0])),
                    )
                })
                .collect();

            let mut tri_mesh = TriMesh::from_parts(vertices, safe_indices);
            if !had_normals {
                tri_mesh.recompute_normals();
            }
            if let Some(bake) = mesh_bake_mat {
                tri_mesh.transform_in_place(bake);
            }

            let name = if primitives.len() == 1 {
                node_name.clone()
            } else {
                format!("{node_name}_prim{pidx}")
            };
            let mesh_id = scene.add_mesh(format!("{name}_Mesh"), tri_mesh);
            let mat_id = prim
                .material()
                .index()
                .and_then(|idx| mat_map.get(&idx).copied())
                .or(default_mat);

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
    } else {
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
            &child,
            child_parent,
            child_reflection,
            buffers,
            mat_map,
            default_mat,
            visited_nodes,
            created,
        )?;
    }

    visited_nodes.remove(&node.index());
    Ok(())
}

/// Export all visible entities, PBR materials (including `alphaMode`, `alphaCutoff`, `doubleSided`,
/// `KHR_materials_emissive_strength`, `KHR_materials_transmission`, `KHR_materials_ior`),
/// and embedded textures in `scene` to a self-contained binary glTF 2.0 (`.glb`) byte buffer.
pub fn export_glb_bytes(scene: &Scene) -> Result<Vec<u8>, IoError> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut gltf_images = Vec::new();
    let mut gltf_textures = Vec::new();
    let mut gltf_materials = Vec::new();
    let mut gltf_meshes = Vec::new();
    let mut gltf_nodes = Vec::new();
    let mut extensions_used: BTreeSet<&'static str> = BTreeSet::new();

    let align4 = |buf: &mut Vec<u8>| {
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    };

    // 1. Pack textures as embedded PNG buffer views
    let mut tex_idx_map: HashMap<TextureId, usize> = HashMap::new();
    for (&tid, tex) in &scene.textures {
        let mut png_bytes = Vec::new();
        if let Some(img_buf) =
            image::RgbaImage::from_raw(tex.width, tex.height, tex.pixels.clone())
        {
            let mut cursor = std::io::Cursor::new(&mut png_bytes);
            if img_buf
                .write_to(&mut cursor, image::ImageFormat::Png)
                .is_ok()
            {
                align4(&mut bin);
                let byte_offset = bin.len();
                bin.extend_from_slice(&png_bytes);
                let bv_idx = buffer_views.len();
                buffer_views.push(json!({
                    "buffer": 0,
                    "byteOffset": byte_offset,
                    "byteLength": png_bytes.len(),
                }));
                let img_idx = gltf_images.len();
                gltf_images.push(json!({
                    "name": tex.name,
                    "mimeType": "image/png",
                    "bufferView": bv_idx,
                }));
                let t_idx = gltf_textures.len();
                gltf_textures.push(json!({ "source": img_idx }));
                tex_idx_map.insert(tid, t_idx);
            }
        }
    }

    // 2. Pack PBR materials + KHR_* extensions
    let mut mat_idx_map: HashMap<MaterialId, usize> = HashMap::new();
    for (&mid, mat) in &scene.materials {
        let mut pbr = json!({
            "baseColorFactor": mat.base_color,
            "metallicFactor": mat.metallic.clamp(0.0, 1.0),
            "roughnessFactor": mat.roughness.clamp(0.0, 1.0),
        });
        if let Some(tid) = mat.albedo_texture
            && let Some(&t_idx) = tex_idx_map.get(&tid)
        {
            pbr["baseColorTexture"] = json!({ "index": t_idx });
        }

        let has_emissive = mat.emissive_strength > 0.0
            && (mat.emissive[0] > 0.0 || mat.emissive[1] > 0.0 || mat.emissive[2] > 0.0);
        let emissive_factor = if has_emissive {
            [
                mat.emissive[0].clamp(0.0, 1.0),
                mat.emissive[1].clamp(0.0, 1.0),
                mat.emissive[2].clamp(0.0, 1.0),
            ]
        } else {
            [0.0, 0.0, 0.0]
        };

        let alpha_mode_str = match mat.alpha_mode {
            AlphaMode::Opaque => "OPAQUE",
            AlphaMode::Mask => "MASK",
            AlphaMode::Blend => "BLEND",
        };

        let mut mat_obj = json!({
            "name": mat.name,
            "pbrMetallicRoughness": pbr,
            "emissiveFactor": emissive_factor,
            "alphaMode": alpha_mode_str,
            "doubleSided": mat.double_sided,
        });
        if mat.alpha_mode == AlphaMode::Mask {
            mat_obj["alphaCutoff"] = json!(mat.alpha_cutoff.clamp(0.0, 1.0));
        }
        if let Some(tid) = mat.normal_texture
            && let Some(&t_idx) = tex_idx_map.get(&tid)
        {
            mat_obj["normalTexture"] = json!({ "index": t_idx });
        }

        let mut ext_map = serde_json::Map::new();
        if has_emissive && (mat.emissive_strength - 1.0).abs() > 1e-4 {
            extensions_used.insert("KHR_materials_emissive_strength");
            ext_map.insert(
                "KHR_materials_emissive_strength".into(),
                json!({ "emissiveStrength": mat.emissive_strength.max(0.0) }),
            );
        }
        if mat.transmission > 1e-5 {
            extensions_used.insert("KHR_materials_transmission");
            ext_map.insert(
                "KHR_materials_transmission".into(),
                json!({ "transmissionFactor": mat.transmission.clamp(0.0, 1.0) }),
            );
        }
        if (mat.ior - 1.5).abs() > 1e-4 {
            extensions_used.insert("KHR_materials_ior");
            ext_map.insert(
                "KHR_materials_ior".into(),
                json!({ "ior": mat.ior.clamp(1.0, 4.0) }),
            );
        }
        if !ext_map.is_empty() {
            mat_obj["extensions"] = Value::Object(ext_map);
        }

        let idx = gltf_materials.len();
        gltf_materials.push(mat_obj);
        mat_idx_map.insert(mid, idx);
    }

    // 3. Pack visible entities + meshes with:
    //    - glTF mesh instancing across shared (MeshId, MaterialId, neg_det)
    //    - exact quantized (pos, normal, uv) vertex deduplication
    //    - compact u16 index buffers (50% smaller!) whenever vertex count <= 65535
    let flip_x = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
    let mut mesh_cache: HashMap<(bary_scene::MeshId, Option<MaterialId>, bool), usize> =
        HashMap::new();
    let mut root_nodes = Vec::new();
    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(mid) = ent.mesh_id else { continue };
        let Some(asset) = scene.meshes.get(&mid) else {
            continue;
        };
        if asset.mesh.vertices.is_empty() || asset.mesh.indices.is_empty() {
            continue;
        }

        let world_mat = scene.world_matrix(eid);
        let det = world_mat.determinant();
        let neg_det = det.is_finite() && det < 0.0;
        let world_tf = if neg_det {
            Transform::from_mat4(world_mat * flip_x).sanitized()
        } else {
            Transform::from_mat4(world_mat).sanitized()
        };

        let cache_key = (mid, ent.material_id, neg_det);
        let mesh_idx = if let Some(&cached_idx) = mesh_cache.get(&cache_key) {
            cached_idx
        } else {
            let export_mesh_cow = if neg_det {
                std::borrow::Cow::Owned(asset.mesh.transformed(flip_x))
            } else {
                std::borrow::Cow::Borrowed(&asset.mesh)
            };
            let (dedup_verts, dedup_indices) = deduplicate_gltf_mesh(&export_mesh_cow);

            // Positions
            let mut pos_min = [f32::INFINITY; 3];
            let mut pos_max = [f32::NEG_INFINITY; 3];
            align4(&mut bin);
            let pos_off = bin.len();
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
                bin.extend_from_slice(bytemuck::bytes_of(&p));
            }
            let pos_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": pos_off,
                "byteLength": dedup_verts.len() * 12,
                "target": 34962
            }));
            let pos_acc = accessors.len();
            accessors.push(json!({
                "bufferView": pos_bv,
                "componentType": 5126,
                "count": dedup_verts.len(),
                "type": "VEC3",
                "min": pos_min,
                "max": pos_max,
            }));

            // Normals
            align4(&mut bin);
            let norm_off = bin.len();
            for v in &dedup_verts {
                let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array();
                bin.extend_from_slice(bytemuck::bytes_of(&n));
            }
            let norm_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": norm_off,
                "byteLength": dedup_verts.len() * 12,
                "target": 34962
            }));
            let norm_acc = accessors.len();
            accessors.push(json!({
                "bufferView": norm_bv,
                "componentType": 5126,
                "count": dedup_verts.len(),
                "type": "VEC3",
            }));

            // UVs
            align4(&mut bin);
            let uv_off = bin.len();
            for v in &dedup_verts {
                let uv = [
                    if v.uv[0].is_finite() { v.uv[0] } else { 0.0 },
                    if v.uv[1].is_finite() { v.uv[1] } else { 0.0 },
                ];
                bin.extend_from_slice(bytemuck::bytes_of(&uv));
            }
            let uv_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": uv_off,
                "byteLength": dedup_verts.len() * 8,
                "target": 34962
            }));
            let uv_acc = accessors.len();
            accessors.push(json!({
                "bufferView": uv_bv,
                "componentType": 5126,
                "count": dedup_verts.len(),
                "type": "VEC2",
            }));

            // Indices: compact u16 (componentType 5123) whenever <= 65535 vertices, else u32 (5125)
            align4(&mut bin);
            let idx_off = bin.len();
            let (idx_comp_type, idx_byte_len) = if dedup_verts.len() <= u16::MAX as usize {
                for &ix in &dedup_indices {
                    bin.extend_from_slice(&(ix as u16).to_le_bytes());
                }
                (5123u32, dedup_indices.len() * 2)
            } else {
                bin.extend_from_slice(bytemuck::cast_slice(&dedup_indices));
                (5125u32, dedup_indices.len() * 4)
            };
            let idx_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0,
                "byteOffset": idx_off,
                "byteLength": idx_byte_len,
                "target": 34963
            }));
            let idx_acc = accessors.len();
            accessors.push(json!({
                "bufferView": idx_bv,
                "componentType": idx_comp_type,
                "count": dedup_indices.len(),
                "type": "SCALAR",
            }));

            let mut prim = json!({
                "attributes": {
                    "POSITION": pos_acc,
                    "NORMAL": norm_acc,
                    "TEXCOORD_0": uv_acc,
                },
                "indices": idx_acc,
            });
            if let Some(mat_id) = ent.material_id
                && let Some(&m_idx) = mat_idx_map.get(&mat_id)
            {
                prim["material"] = json!(m_idx);
            }
            let m_idx = gltf_meshes.len();
            gltf_meshes.push(json!({
                "name": asset.name,
                "primitives": [prim],
            }));
            mesh_cache.insert(cache_key, m_idx);
            m_idx
        };

        let node_idx = gltf_nodes.len();
        gltf_nodes.push(json!({
            "name": ent.name,
            "mesh": mesh_idx,
            "translation": world_tf.translation.to_array(),
            "rotation": [
                world_tf.rotation.x,
                world_tf.rotation.y,
                world_tf.rotation.z,
                world_tf.rotation.w,
            ],
            "scale": world_tf.scale.to_array(),
        }));
        root_nodes.push(node_idx);
    }

    align4(&mut bin);

    let mut gltf_doc = json!({
        "asset": {
            "version": "2.0",
            "generator": "Bary Studio glTF 2.0 Exporter",
        },
        "scene": 0,
        "scenes": [{ "name": scene.name, "nodes": root_nodes }],
        "nodes": gltf_nodes,
        "meshes": gltf_meshes,
        "materials": gltf_materials,
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !gltf_images.is_empty() {
        gltf_doc["images"] = json!(gltf_images);
        gltf_doc["textures"] = json!(gltf_textures);
    }
    if !extensions_used.is_empty() {
        let exts: Vec<&str> = extensions_used.into_iter().collect();
        gltf_doc["extensionsUsed"] = json!(exts);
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

/// Exact quantized (position, normal, uv) vertex deduplication for compact indexed glTF export.
fn deduplicate_gltf_mesh(mesh: &TriMesh) -> (Vec<Vertex>, Vec<u32>) {
    let q = |v: f32, scale: f32| -> i64 {
        if v.is_finite() {
            (v as f64 * scale as f64).round().clamp(-1e15, 1e15) as i64
        } else {
            0
        }
    };
    let mut map: HashMap<[i64; 8], u32> = HashMap::with_capacity(mesh.vertices.len());
    let mut out_verts: Vec<Vertex> = Vec::with_capacity(mesh.vertices.len());
    let mut out_indices: Vec<u32> = Vec::with_capacity(mesh.indices.len());
    let v_len = mesh.vertices.len();

    for &old_i in &mesh.indices {
        if (old_i as usize) >= v_len {
            continue;
        }
        let v = mesh.vertices[old_i as usize];
        let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array();
        let key = [
            q(v.position[0], 1e5),
            q(v.position[1], 1e5),
            q(v.position[2], 1e5),
            q(n[0], 1e3),
            q(n[1], 1e3),
            q(n[2], 1e3),
            q(v.uv[0], 1e4),
            q(v.uv[1], 1e4),
        ];
        let new_i = *map.entry(key).or_insert_with(|| {
            let idx = out_verts.len() as u32;
            out_verts.push(v);
            idx
        });
        out_indices.push(new_i);
    }
    (out_verts, out_indices)
}

/// Export all visible entities, PBR materials, and embedded textures in `scene` to a self-contained binary glTF 2.0 (`.glb`).
pub fn export_glb(scene: &Scene, path: &Path) -> Result<(), IoError> {
    let glb = export_glb_bytes(scene)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, glb)?;
    Ok(())
}
