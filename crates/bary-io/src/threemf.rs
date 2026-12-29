//! 3MF (3D Manufacturing Format, Core Spec 1.2.3 + Materials Extension 1.2.1) importer & exporter
//! with zero external ZIP/XML dependencies. Produces and reads compressed OPC/ZIP `.3mf` packages
//! with instanced meshes, sRGB base materials, and `<m:colorgroup>` per-vertex `COLOR_0` colors,
//! directly compatible with Bambu Studio, PrusaSlicer, OrcaSlicer, Cura, and Microsoft 3D Builder.

use crate::IoError;
use bary_geo::Vertex;
#[cfg(feature = "full-io")]
use bary_geo::TriMesh;
#[cfg(feature = "full-io")]
use bary_math::{Mat4, Transform, Vec2, Vec3};
use bary_scene::Scene;
#[cfg(feature = "full-io")]
use bary_scene::{Entity, EntityId, MaterialId, PbrMaterial};
use std::fmt::Write as _;
use std::path::Path;

const CONTENT_TYPES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>
"#;

const RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>
"#;

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Pack Bary linear RGBA color as 3MF Core Spec §5.1.1 sRGB `0xRRGGBBAA`.
fn pack_srgb_rgba(c: [f32; 4]) -> u32 {
    let r = crate::cpu_pathtrace::lin_to_srgb_u8(if c[0].is_finite() { c[0] } else { 0.0 }) as u32;
    let g = crate::cpu_pathtrace::lin_to_srgb_u8(if c[1].is_finite() { c[1] } else { 0.0 }) as u32;
    let b = crate::cpu_pathtrace::lin_to_srgb_u8(if c[2].is_finite() { c[2] } else { 0.0 }) as u32;
    let a =
        (if c[3].is_finite() { c[3].clamp(0.0, 1.0) } else { 1.0 } * 255.0).round() as u8 as u32;
    (r << 24) | (g << 16) | (b << 8) | a
}

#[cfg(feature = "full-io")]
fn srgb_u8_to_lin(u: u8) -> f32 {
    let x = f32::from(u) / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Parse 3MF `#RRGGBB` or `#RRGGBBAA` sRGB hex color into Bary linear RGBA.
#[cfg(feature = "full-io")]
fn parse_hex_rgba(s: &str) -> [f32; 4] {
    let h = s.trim().strip_prefix('#').unwrap_or(s.trim());
    let byte = |i: usize| -> u8 {
        h.get(i..i + 2)
            .and_then(|p| u8::from_str_radix(p, 16).ok())
            .unwrap_or(0xFF)
    };
    if h.len() >= 6 {
        let r = srgb_u8_to_lin(byte(0));
        let g = srgb_u8_to_lin(byte(2));
        let b = srgb_u8_to_lin(byte(4));
        let a = if h.len() >= 8 { f32::from(byte(6)) / 255.0 } else { 1.0 };
        [r, g, b, a]
    } else {
        [0.8, 0.8, 0.8, 1.0]
    }
}

fn has_vertex_colors(verts: &[Vertex]) -> bool {
    verts.iter().any(|v| {
        v.color.iter().all(|c| c.is_finite())
            && ((v.color[0] - 1.0).abs() > 1e-4
                || (v.color[1] - 1.0).abs() > 1e-4
                || (v.color[2] - 1.0).abs() > 1e-4
                || (v.color[3] - 1.0).abs() > 1e-4)
    })
}

/// Write Bary linear RGBA color as 3MF Core Spec §5.1.1 sRGB `#RRGGBBAA` directly into `out`.
fn write_hex_rgba(out: &mut String, c: [f32; 4]) {
    let _ = write!(out, "#{:08X}", pack_srgb_rgba(c));
}

/// Convert a Bary world matrix (Y-up meters, column-major) into a 3MF Core Spec §4.1.2
/// positive-determinant row-vector 4x3 affine transform in Z-up millimeters (`(X, -Z, Y) * 1000`).
/// When `mirrored` is true (`det < 0`), `c0` is negated to match the X-mirrored, winding-flipped
/// `<object>` mesh so `det(item_transform) > 0` for slicer manifold safety.
fn world_to_3mf_transform(wm: bary_math::Mat4, mirrored: bool) -> [f32; 12] {
    let c0 = if mirrored { -wm.x_axis } else { wm.x_axis };
    let c1 = wm.y_axis;
    let c2 = wm.z_axis;
    let c3 = wm.w_axis;
    let raw = [
        c0.x, -c0.z, c0.y,
        -c2.x, c2.z, -c2.y,
        c1.x, -c1.z, c1.y,
        c3.x * 1000.0, -c3.z * 1000.0, c3.y * 1000.0,
    ];
    let mut out = [0.0f32; 12];
    for i in 0..12 {
        out[i] = if raw[i].is_finite() { raw[i] } else { 0.0 };
    }
    out
}

fn is_identity_3mf(t: &[f32; 12]) -> bool {
    for (i, &a) in t.iter().enumerate() {
        let target = if i == 0 || i == 4 || i == 8 { 1.0 } else { 0.0 };
        if (a - target).abs() >= 1e-5 {
            return false;
        }
    }
    true
}

/// Build the compressed `.3mf` OPC ZIP archive in memory.
/// Deduplicates shared `(MeshId, MaterialId, mirrored)` geometry into shared `<object>` resources
/// referenced via 3MF Core Spec `<item objectid="..." transform="..."/>` instances, and emits
/// 3MF Materials Extension `<m:colorgroup>` resources whenever meshes carry per-vertex `COLOR_0`.
#[inline(never)]
pub fn export_3mf_bytes(scene: &Scene) -> Result<Vec<u8>, IoError> {
    let any_vc = scene.entities.keys().any(|&eid| {
        scene.is_effectively_visible(eid)
            && scene
                .entities
                .get(&eid)
                .and_then(|e| e.mesh_id)
                .and_then(|mid| scene.meshes.get(&mid))
                .is_some_and(|a| {
                    !a.mesh.vertices.is_empty()
                        && a.mesh.indices.len() >= 3
                        && has_vertex_colors(&a.mesh.vertices)
                })
    });

    let mut xml = String::with_capacity(32 * 1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    if any_vc {
        xml.push_str(
            "<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:m=\"http://schemas.microsoft.com/3dmanufacturing/material/2015/02\">\n",
        );
    } else {
        xml.push_str(
            "<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n",
        );
    }
    let _ = writeln!(
        xml,
        "  <metadata name=\"Title\">{}</metadata>",
        xml_escape(&scene.name)
    );
    xml.push_str("  <metadata name=\"Application\">Bary Studio</metadata>\n");
    xml.push_str("  <resources>\n");

    // 1. Pack base materials (id = 1; BTreeMap is already sorted by MaterialId)
    xml.push_str("    <basematerials id=\"1\">\n");
    xml.push_str("      <base name=\"Default\" displaycolor=\"#CCCCCCFF\"/>\n");
    for m in scene.materials.values() {
        let _ = write!(xml, "      <base name=\"{}\" displaycolor=\"", xml_escape(&m.name));
        write_hex_rgba(&mut xml, m.base_color);
        xml.push_str("\"/>\n");
    }
    xml.push_str("    </basematerials>\n");

    // 2. Deduplicate visible entity meshes into shared `<object>` resources in local Z-up mm
    //    using a flat Vec<u64> stride-3 cache [mesh_id, (pindex<<1)|mirrored, obj_id].
    let mut next_obj_id = 2u32;
    let mut obj_cache: Vec<u64> = Vec::new();
    let mut build_xml = String::new();

    for &eid in scene.entities.keys() {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(ent) = scene.entities.get(&eid) else {
            continue;
        };
        let Some(mid) = ent.mesh_id else { continue };
        let Some(asset) = scene.meshes.get(&mid) else {
            continue;
        };
        if asset.mesh.vertices.is_empty() || asset.mesh.indices.len() < 3 {
            continue;
        }

        let wm = scene.world_matrix(eid);
        let mirrored = wm.determinant() < 0.0;
        let pindex = ent
            .material_id
            .and_then(|id| scene.materials.keys().position(|&k| k == id))
            .map_or(0u32, |i| (i + 1) as u32);
        let tag = (u64::from(pindex) << 1) | u64::from(mirrored);

        let mut obj_id = 0u32;
        for entry in obj_cache.chunks_exact(3) {
            if entry[0] == mid.0 && entry[1] == tag {
                obj_id = entry[2] as u32;
                break;
            }
        }
        if obj_id == 0 {
            let vc_active = has_vertex_colors(&asset.mesh.vertices);
            let mut v_cidx: Vec<u32> = Vec::new();
            let (obj_pid, obj_pindex) = if vc_active {
                let mc = ent
                    .material_id
                    .and_then(|id| scene.materials.get(&id))
                    .map_or([1.0, 1.0, 1.0, 1.0], |m| m.base_color);
                let mut v_packed = Vec::with_capacity(asset.mesh.vertices.len());
                for v in &asset.mesh.vertices {
                    let eff = [
                        v.color[0] * mc[0],
                        v.color[1] * mc[1],
                        v.color[2] * mc[2],
                        v.color[3] * mc[3],
                    ];
                    v_packed.push(pack_srgb_rgba(eff));
                }
                let mut palette = v_packed.clone();
                crate::svg_blueprint::heapsort_by(&mut palette, |a, b| a > b);
                palette.dedup();
                let cg_id = next_obj_id;
                next_obj_id += 1;
                let _ = writeln!(xml, "    <m:colorgroup id=\"{cg_id}\">");
                for &rgba in &palette {
                    let _ = writeln!(xml, "      <m:color color=\"#{rgba:08X}\"/>");
                }
                xml.push_str("    </m:colorgroup>\n");
                v_cidx.reserve(v_packed.len());
                for rgba in v_packed {
                    v_cidx.push(palette.binary_search(&rgba).unwrap_or(0) as u32);
                }
                (cg_id, 0u32)
            } else {
                (1u32, pindex)
            };

            obj_id = next_obj_id;
            next_obj_id += 1;
            obj_cache.extend_from_slice(&[mid.0, tag, u64::from(obj_id)]);

            let obj_name = if asset.name.is_empty() { &ent.name } else { &asset.name };
            let _ = writeln!(
                xml,
                "    <object id=\"{obj_id}\" name=\"{}\" type=\"model\" pid=\"{obj_pid}\" pindex=\"{obj_pindex}\">",
                xml_escape(obj_name)
            );
            xml.push_str("      <mesh>\n        <vertices>\n");
            let x_sign = if mirrored { -1000.0 } else { 1000.0 };
            for v in &asset.mesh.vertices {
                // Convert local Bary meters Y-up -> standard 3MF millimeters Z-up (X, -Z, Y) * 1000
                let x = if v.position[0].is_finite() { v.position[0] * x_sign } else { 0.0 };
                let y = if v.position[2].is_finite() { -v.position[2] * 1000.0 } else { 0.0 };
                let z = if v.position[1].is_finite() { v.position[1] * 1000.0 } else { 0.0 };
                let _ = writeln!(xml, "          <vertex x=\"{x:.4}\" y=\"{y:.4}\" z=\"{z:.4}\"/>");
            }
            xml.push_str("        </vertices>\n        <triangles>\n");
            let v_len = asset.mesh.vertices.len() as u32;
            for tri in asset.mesh.indices.chunks_exact(3) {
                if tri[0] < v_len && tri[1] < v_len && tri[2] < v_len {
                    let (v2, v3) = if mirrored { (tri[2], tri[1]) } else { (tri[1], tri[2]) };
                    if vc_active {
                        let c0 = v_cidx[tri[0] as usize];
                        let c1 = v_cidx[v2 as usize];
                        let c2 = v_cidx[v3 as usize];
                        if c0 == c1 && c1 == c2 {
                            let _ = writeln!(
                                xml,
                                "          <triangle v1=\"{}\" v2=\"{v2}\" v3=\"{v3}\" p1=\"{c0}\"/>",
                                tri[0]
                            );
                        } else {
                            let _ = writeln!(
                                xml,
                                "          <triangle v1=\"{}\" v2=\"{v2}\" v3=\"{v3}\" p1=\"{c0}\" p2=\"{c1}\" p3=\"{c2}\"/>",
                                tri[0]
                            );
                        }
                    } else {
                        let _ = writeln!(
                            xml,
                            "          <triangle v1=\"{}\" v2=\"{v2}\" v3=\"{v3}\"/>",
                            tri[0]
                        );
                    }
                }
            }
            xml.push_str("        </triangles>\n      </mesh>\n    </object>\n");
        }

        let t = world_to_3mf_transform(wm, mirrored);
        let _ = write!(build_xml, "    <item objectid=\"{obj_id}\"");
        if !is_identity_3mf(&t) {
            build_xml.push_str(" transform=\"");
            for (i, &val) in t.iter().enumerate() {
                if i > 0 {
                    build_xml.push(' ');
                }
                let _ = write!(build_xml, "{val:.5}");
            }
            build_xml.push('"');
        }
        build_xml.push_str("/>\n");
    }

    xml.push_str("  </resources>\n  <build>\n");
    xml.push_str(&build_xml);
    xml.push_str("  </build>\n</model>\n");

    let entries: [(&str, &[u8]); 3] = [
        ("[Content_Types].xml", CONTENT_TYPES_XML.as_bytes()),
        ("_rels/.rels", RELS_XML.as_bytes()),
        ("3D/3dmodel.model", xml.as_bytes()),
    ];
    build_deflated_zip(&entries)
}

/// Export all visible scene geometry to a compressed `.3mf` file on disk.
pub fn export_3mf(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    let bytes = export_3mf_bytes(scene)?;
    crate::write_file_ensuring_parent(path.as_ref(), &bytes)
}

// ============================================================================
// Zero-Dependency 3MF Importer (OPC/ZIP Central Directory + XML + Colorgroup)
// ============================================================================

#[cfg(feature = "full-io")]
const MAX_3MF_XML_BYTES: usize = 64 * 1024 * 1024;

#[cfg(feature = "full-io")]
fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(off..off + 2)?.try_into().ok()?))
}

#[cfg(feature = "full-io")]
fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

/// Locate and decompress `3D/3dmodel.model` (or first `.model` part) from a 3MF ZIP archive.
#[cfg(feature = "full-io")]
fn extract_3mf_model_xml(zip: &[u8]) -> Result<String, IoError> {
    let bad = |msg: &str| IoError::UnsupportedFormat(format!("3mf: {msg}"));
    if zip.len() < 22 {
        return Err(bad("archive too short"));
    }
    let min_eocd = zip.len().saturating_sub(65_557);
    let mut eocd = None;
    let mut pos = zip.len() - 22;
    loop {
        if &zip[pos..pos + 4] == b"PK\x05\x06" {
            eocd = Some(pos);
            break;
        }
        if pos == min_eocd {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd.ok_or_else(|| bad("missing ZIP EOCD"))?;
    let cd_count = read_u16_le(zip, eocd + 10).ok_or_else(|| bad("bad EOCD"))? as usize;
    let cd_offset = read_u32_le(zip, eocd + 16).ok_or_else(|| bad("bad EOCD"))? as usize;

    let mut cur = cd_offset;
    let mut best: Option<(u16, usize, usize, usize)> = None; // (method, comp_size, uncomp_size, local_off)
    for _ in 0..cd_count {
        if cur + 46 > zip.len() || &zip[cur..cur + 4] != b"PK\x01\x02" {
            break;
        }
        let method = read_u16_le(zip, cur + 10).unwrap_or(99);
        let comp_size = read_u32_le(zip, cur + 20).unwrap_or(0) as usize;
        let uncomp_size = read_u32_le(zip, cur + 24).unwrap_or(0) as usize;
        let name_len = read_u16_le(zip, cur + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(zip, cur + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(zip, cur + 32).unwrap_or(0) as usize;
        let local_off = read_u32_le(zip, cur + 42).unwrap_or(0) as usize;
        let name_end = cur + 46 + name_len;
        if name_end > zip.len() {
            break;
        }
        if let Ok(name) = std::str::from_utf8(&zip[cur + 46..name_end]) {
            let lower = name.trim_start_matches('/').to_ascii_lowercase();
            if lower == "3d/3dmodel.model" {
                best = Some((method, comp_size, uncomp_size, local_off));
                break;
            }
            if best.is_none() && lower.ends_with(".model") {
                best = Some((method, comp_size, uncomp_size, local_off));
            }
        }
        cur = name_end + extra_len + comment_len;
    }

    let (method, comp_size, uncomp_size, local_off) =
        best.ok_or_else(|| bad("missing 3D/3dmodel.model entry"))?;
    if uncomp_size > MAX_3MF_XML_BYTES {
        return Err(bad("model XML exceeds 64 MiB limit"));
    }
    if local_off + 30 > zip.len() || &zip[local_off..local_off + 4] != b"PK\x03\x04" {
        return Err(bad("corrupt local ZIP header"));
    }
    let lname = read_u16_le(zip, local_off + 26).unwrap_or(0) as usize;
    let lextra = read_u16_le(zip, local_off + 28).unwrap_or(0) as usize;
    let start = local_off + 30 + lname + lextra;
    let end = start.checked_add(comp_size).ok_or_else(|| bad("overflow"))?;
    let payload = zip.get(start..end).ok_or_else(|| bad("truncated entry"))?;

    let raw = match method {
        0 => payload.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(payload, MAX_3MF_XML_BYTES)
            .map_err(|_| bad("deflate decompression failed"))?,
        _ => return Err(bad("unsupported ZIP compression method")),
    };
    String::from_utf8(raw).map_err(|_| bad("3dmodel.model is not valid UTF-8"))
}

#[cfg(feature = "full-io")]
fn xml_unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Extract an attribute value by exact name (boundary-checked against preceding whitespace).
#[cfg(feature = "full-io")]
fn xml_attr<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let kbytes = key.as_bytes();
    let mut i = 0usize;
    while i + kbytes.len() + 2 < bytes.len() {
        if bytes[i].is_ascii_whitespace()
            && bytes[i + 1..].starts_with(kbytes)
            && bytes.get(i + 1 + kbytes.len()) == Some(&b'=')
        {
            let qpos = i + 2 + kbytes.len();
            let q = *bytes.get(qpos)?;
            if q == b'"' || q == b'\'' {
                let start = qpos + 1;
                if let Some(rel) = tag[start..].find(q as char) {
                    return Some(&tag[start..start + rel]);
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg(feature = "full-io")]
fn parse_f32_attr(tag: &str, key: &str) -> Option<f32> {
    xml_attr(tag, key)?.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

#[cfg(feature = "full-io")]
fn parse_u32_attr(tag: &str, key: &str) -> Option<u32> {
    xml_attr(tag, key)?.trim().parse::<u32>().ok()
}

/// Convert a 3MF Core Spec §4.1.2 row-vector 4x3 affine transform (Z-up in `unit_scale` meters)
/// back into a Bary world matrix (Y-up meters, column-major): `B = S^T M S`, `t_b = u * S^T t`.
#[cfg(feature = "full-io")]
fn threemf_transform_to_bary(t: &[f32; 12], unit_scale: f32) -> Mat4 {
    Mat4::from_cols_array(&[
        t[0], t[2], -t[1], 0.0,
        t[6], t[8], -t[7], 0.0,
        -t[3], -t[5], t[4], 0.0,
        t[9] * unit_scale, t[11] * unit_scale, -t[10] * unit_scale, 1.0,
    ])
}

#[cfg(feature = "full-io")]
struct Parsed3mfTri {
    v: [u32; 3],
    pid: Option<u32>,
    p: [Option<u32>; 3],
}

#[cfg(feature = "full-io")]
struct Parsed3mfObj {
    id: u32,
    name: String,
    pid: Option<u32>,
    pindex: Option<u32>,
    verts: Vec<[f32; 3]>,
    tris: Vec<Parsed3mfTri>,
}

#[cfg(feature = "full-io")]
type BaseMatGroup = (u32, Vec<(String, [f32; 4])>);
#[cfg(feature = "full-io")]
type Built3mfObj = (u32, String, bary_scene::MeshId, Option<MaterialId>, TriMesh);

/// Import a `.3mf` archive from raw bytes into `scene`, restoring instanced meshes, transforms,
/// `<basematerials>` sRGB colors, and `<m:colorgroup>` per-vertex `COLOR_0` attributes.
#[cfg(feature = "full-io")]
#[inline(never)]
pub fn import_3mf_bytes(
    scene: &mut Scene,
    bytes: &[u8],
    fallback_name: &str,
) -> Result<Vec<EntityId>, IoError> {
    let xml = extract_3mf_model_xml(bytes)?;
    let mut unit_scale = 1e-3f32;
    let mut base_groups: Vec<BaseMatGroup> = Vec::new();
    let mut color_groups: Vec<(u32, Vec<[f32; 4]>)> = Vec::new();
    let mut objects: Vec<Parsed3mfObj> = Vec::new();
    let mut items: Vec<(u32, Option<[f32; 12]>)> = Vec::new();

    let mut cur_base: Option<usize> = None;
    let mut cur_cg: Option<usize> = None;
    let mut cur_obj: Option<usize> = None;

    let mut rest = xml.as_str();
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        let Some(gt) = rest.find('>') else { break };
        let tag = rest[..gt].trim();
        rest = &rest[gt + 1..];
        if tag.is_empty() || tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        let closing = tag.starts_with('/');
        let name_slice = tag.trim_start_matches('/');
        let raw_name = name_slice
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        let local_name = raw_name.rsplit(':').next().unwrap_or(raw_name);
        if closing {
            match local_name {
                "basematerials" => cur_base = None,
                "colorgroup" => cur_cg = None,
                "object" => cur_obj = None,
                _ => {}
            }
            continue;
        }

        match local_name {
            "model" => {
                if let Some(u) = xml_attr(tag, "unit") {
                    unit_scale = match u.trim().to_ascii_lowercase().as_str() {
                        "micron" => 1e-6,
                        "millimeter" => 1e-3,
                        "centimeter" => 1e-2,
                        "inch" => 0.0254,
                        "foot" => 0.3048,
                        "meter" => 1.0,
                        _ => 1e-3,
                    };
                }
            }
            "basematerials" => {
                if let Some(id) = parse_u32_attr(tag, "id") {
                    base_groups.push((id, Vec::new()));
                    cur_base = Some(base_groups.len() - 1);
                }
            }
            "base" => {
                if let Some(idx) = cur_base {
                    let name = xml_attr(tag, "name")
                        .map(xml_unescape)
                        .unwrap_or_else(|| "Material".to_string());
                    let color = xml_attr(tag, "displaycolor")
                        .map(parse_hex_rgba)
                        .unwrap_or([0.8, 0.8, 0.8, 1.0]);
                    base_groups[idx].1.push((name, color));
                }
            }
            "colorgroup" => {
                if let Some(id) = parse_u32_attr(tag, "id") {
                    color_groups.push((id, Vec::new()));
                    cur_cg = Some(color_groups.len() - 1);
                }
            }
            "color" => {
                if let Some(idx) = cur_cg
                    && let Some(c) = xml_attr(tag, "color")
                {
                    color_groups[idx].1.push(parse_hex_rgba(c));
                }
            }
            "object" => {
                if let Some(id) = parse_u32_attr(tag, "id") {
                    let name = xml_attr(tag, "name")
                        .map(xml_unescape)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("{fallback_name}_{id}"));
                    objects.push(Parsed3mfObj {
                        id,
                        name,
                        pid: parse_u32_attr(tag, "pid"),
                        pindex: parse_u32_attr(tag, "pindex"),
                        verts: Vec::new(),
                        tris: Vec::new(),
                    });
                    cur_obj = Some(objects.len() - 1);
                }
            }
            "vertex" => {
                if let Some(idx) = cur_obj
                    && let (Some(x), Some(y), Some(z)) = (
                        parse_f32_attr(tag, "x"),
                        parse_f32_attr(tag, "y"),
                        parse_f32_attr(tag, "z"),
                    )
                {
                    // Inverse of (X, -Z, Y) * 1000: Bary Y-up meters = (x, z, -y) * unit_scale
                    objects[idx]
                        .verts
                        .push([x * unit_scale, z * unit_scale, -y * unit_scale]);
                }
            }
            "triangle" => {
                if let Some(idx) = cur_obj
                    && let (Some(v1), Some(v2), Some(v3)) = (
                        parse_u32_attr(tag, "v1"),
                        parse_u32_attr(tag, "v2"),
                        parse_u32_attr(tag, "v3"),
                    )
                {
                    objects[idx].tris.push(Parsed3mfTri {
                        v: [v1, v2, v3],
                        pid: parse_u32_attr(tag, "pid"),
                        p: [
                            parse_u32_attr(tag, "p1"),
                            parse_u32_attr(tag, "p2"),
                            parse_u32_attr(tag, "p3"),
                        ],
                    });
                }
            }
            "item" => {
                if let Some(oid) = parse_u32_attr(tag, "objectid") {
                    let mat = xml_attr(tag, "transform").and_then(|s| {
                        let mut vals = [0.0f32; 12];
                        let mut n = 0usize;
                        for tok in s.split_whitespace() {
                            if n < 12 {
                                let v = tok.parse::<f32>().ok()?;
                                if !v.is_finite() {
                                    return None;
                                }
                                vals[n] = v;
                                n += 1;
                            }
                        }
                        (n == 12).then_some(vals)
                    });
                    items.push((oid, mat));
                }
            }
            _ => {}
        }
    }

    // Register base materials in Scene
    let mut base_mat_ids: Vec<(u32, Vec<MaterialId>)> = Vec::with_capacity(base_groups.len());
    for (gid, entries) in &base_groups {
        let mut ids = Vec::with_capacity(entries.len());
        for (name, color) in entries {
            let mut mat = PbrMaterial::default_clay(MaterialId(0), name.clone());
            mat.base_color = *color;
            ids.push(scene.add_material(mat));
        }
        base_mat_ids.push((*gid, ids));
    }

    let lookup_cg = |pid: u32, idx: u32| -> Option<[f32; 4]> {
        color_groups
            .iter()
            .find(|(id, _)| *id == pid)
            .and_then(|(_, cols)| cols.get(idx as usize).copied())
    };
    let lookup_bm = |pid: u32, idx: u32| -> Option<MaterialId> {
        base_mat_ids
            .iter()
            .find(|(id, _)| *id == pid)
            .and_then(|(_, ids)| ids.get(idx as usize).copied())
    };

    if items.is_empty() {
        for obj in &objects {
            if !obj.tris.is_empty() {
                items.push((obj.id, None));
            }
        }
    }

    // Build shared (MeshId, Option<MaterialId>, TriMesh) cache per object id
    let mut built: Vec<Built3mfObj> = Vec::new();
    let mut created = Vec::new();
    let mut vc_white_mat: Option<MaterialId> = None;

    for (item_idx, &(oid, raw_t)) in items.iter().enumerate() {
        let pos_in_built = match built.iter().position(|e| e.0 == oid) {
            Some(i) => i,
            None => {
                let Some(obj) = objects.iter().find(|o| o.id == oid) else {
                    continue;
                };
                if obj.verts.is_empty() || obj.tris.is_empty() {
                    continue;
                }
                let v_len = obj.verts.len();
                let mut vertices: Vec<Vertex> = obj
                    .verts
                    .iter()
                    .map(|&p| Vertex::new(Vec3::from_array(p), Vec3::Y, Vec2::ZERO))
                    .collect();
                let mut assigned_color: Vec<Option<u32>> = vec![None; v_len];
                let mut indices = Vec::with_capacity(obj.tris.len() * 3);
                let mut used_vc = false;
                let mut mat_id = obj
                    .pid
                    .and_then(|pid| lookup_bm(pid, obj.pindex.unwrap_or(0)));

                for tri in &obj.tris {
                    if tri.v[0] as usize >= v_len
                        || tri.v[1] as usize >= v_len
                        || tri.v[2] as usize >= v_len
                    {
                        continue;
                    }
                    let eff_pid = tri.pid.or(obj.pid);
                    let p0 = tri.p[0].or(obj.pindex);
                    let p1 = tri.p[1].or(p0);
                    let p2 = tri.p[2].or(p0);

                    if mat_id.is_none()
                        && let (Some(pid), Some(ci)) = (eff_pid, p0)
                    {
                        mat_id = lookup_bm(pid, ci);
                    }

                    let mut out_v = tri.v;
                    if let Some(pid) = eff_pid
                        && color_groups.iter().any(|(id, _)| *id == pid)
                    {
                        let pidxs = [p0, p1, p2];
                        for corner in 0..3 {
                            if let Some(ci) = pidxs[corner]
                                && let Some(col) = lookup_cg(pid, ci)
                            {
                                used_vc = true;
                                let vi = out_v[corner] as usize;
                                let packed = pack_srgb_rgba(col);
                                match assigned_color[vi] {
                                    None => {
                                        vertices[vi].color = col;
                                        assigned_color[vi] = Some(packed);
                                    }
                                    Some(prev) if prev == packed => {}
                                    Some(_) => {
                                        // Preserve sharp per-face color seams by splitting vertex
                                        let mut dup = vertices[vi];
                                        dup.color = col;
                                        let new_idx = vertices.len() as u32;
                                        vertices.push(dup);
                                        assigned_color.push(Some(packed));
                                        out_v[corner] = new_idx;
                                    }
                                }
                            }
                        }
                    }
                    indices.extend_from_slice(&out_v);
                }
                if indices.is_empty() {
                    continue;
                }
                let mut mesh = TriMesh::from_parts(vertices, indices);
                bary_geo::compute_crease_normals(&mut mesh, 38.0);
                if used_vc {
                    let wm = *vc_white_mat.get_or_insert_with(|| {
                        let mut m = PbrMaterial::default_clay(MaterialId(0), "VertexColor");
                        m.base_color = [1.0, 1.0, 1.0, 1.0];
                        scene.add_material(m)
                    });
                    mat_id = Some(wm);
                } else if mat_id.is_none() {
                    mat_id = Some(scene.add_material(PbrMaterial::default_clay(
                        MaterialId(0),
                        format!("{}_Mat", obj.name),
                    )));
                }
                let mesh_id = scene.add_mesh(obj.name.clone(), mesh.clone());
                built.push((oid, obj.name.clone(), mesh_id, mat_id, mesh));
                built.len() - 1
            }
        };

        let (_, ref base_name, shared_mid, mat_id, ref base_mesh) = built[pos_in_built];
        let (mesh_id, transform) = if let Some(t) = raw_t {
            let m = threemf_transform_to_bary(&t, unit_scale);
            let det = m.determinant();
            let decomposed = if det.is_finite() && det > 1e-10 {
                let (s, r, tr) = m.to_scale_rotation_translation();
                let recon = Mat4::from_scale_rotation_translation(s, r, tr);
                let max_err = m
                    .to_cols_array()
                    .iter()
                    .zip(recon.to_cols_array().iter())
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max);
                if max_err < 1e-3 && s.is_finite() && r.is_finite() && tr.is_finite() {
                    Some(Transform {
                        translation: tr,
                        rotation: r,
                        scale: s,
                    })
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(tf) = decomposed {
                (shared_mid, tf)
            } else {
                let baked = base_mesh.transformed(m);
                let baked_id = scene.add_mesh(format!("{base_name}_{item_idx}"), baked);
                (baked_id, Transform::IDENTITY)
            }
        } else {
            (shared_mid, Transform::IDENTITY)
        };

        let eid = scene.alloc_entity_id();
        let ent_name = if items.iter().filter(|(id, _)| *id == oid).count() > 1 {
            format!("{base_name}_{item_idx}")
        } else {
            base_name.clone()
        };
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: ent_name,
                parent: None,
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
                tags: vec!["imported_3mf".to_string()],
                metadata: Default::default(),
            },
        );
        created.push(eid);
    }

    if created.is_empty() {
        return Err(IoError::UnsupportedFormat("3mf: no buildable meshes found".into()));
    }
    scene.bump_version();
    Ok(created)
}

/// Import a `.3mf` file from disk into `scene`.
#[cfg(feature = "full-io")]
pub fn import_3mf(scene: &mut Scene, path: impl AsRef<Path>) -> Result<Vec<EntityId>, IoError> {
    let path = path.as_ref();
    let bytes = std::fs::read(path)?;
    let fallback = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Model3MF");
    import_3mf_bytes(scene, &bytes, fallback)
}

// ============================================================================
// Minimal Zero-Dependency Standard PKZIP Writer (Deflate Method 8 + IEEE CRC32)
// ============================================================================

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

fn build_deflated_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, IoError> {
    let mut out = Vec::new();
    let mut central_dir = Vec::new();

    for &(name, raw) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(raw);
        let compressed = miniz_oxide::deflate::compress_to_vec(raw, 6);

        let local_offset = out.len() as u32;
        // Local File Header (30 bytes + filename)
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes()); // signature
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed (2.0)
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&8u16.to_le_bytes()); // method 8 = Deflate
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        // Central Directory Header (46 bytes + filename)
        central_dir.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&8u16.to_le_bytes()); // method 8 = Deflate
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        central_dir.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central_dir.len() as u32;
    out.extend_from_slice(&central_dir);

    // End of Central Directory Record (22 bytes)
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // start disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;
    use bary_math::{Mat4, Quat, Transform, Vec3};
    use bary_scene::{MaterialId, PbrMaterial};

    fn extract_zip_entry(zip: &[u8], target: &str) -> String {
        let mut pos = 0usize;
        while pos + 30 <= zip.len() && &zip[pos..pos + 4] == b"PK\x03\x04" {
            let comp_size =
                u32::from_le_bytes(zip[pos + 18..pos + 22].try_into().unwrap()) as usize;
            let name_len =
                u16::from_le_bytes(zip[pos + 26..pos + 28].try_into().unwrap()) as usize;
            let extra_len =
                u16::from_le_bytes(zip[pos + 28..pos + 30].try_into().unwrap()) as usize;
            let name = std::str::from_utf8(&zip[pos + 30..pos + 30 + name_len]).unwrap();
            let data_start = pos + 30 + name_len + extra_len;
            let data_end = data_start + comp_size;
            if name == target {
                let raw =
                    miniz_oxide::inflate::decompress_to_vec(&zip[data_start..data_end]).unwrap();
                return String::from_utf8(raw).unwrap();
            }
            pos = data_end;
        }
        panic!("entry {target} not found in 3MF zip");
    }

    #[test]
    fn threemf_transform_matrix_and_mirrored_determinant_are_exact() {
        let p_local = Vec3::new(2.0, 3.0, 5.0);
        // Translate (1, 4, 7) + rotate +90 deg around Y
        let wm = Mat4::from_scale_rotation_translation(
            Vec3::ONE,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(1.0, 4.0, 7.0),
        );
        let t = world_to_3mf_transform(wm, false);
        let v = [p_local.x * 1000.0, -p_local.z * 1000.0, p_local.y * 1000.0];
        let out = [
            v[0] * t[0] + v[1] * t[3] + v[2] * t[6] + t[9],
            v[0] * t[1] + v[1] * t[4] + v[2] * t[7] + t[10],
            v[0] * t[2] + v[1] * t[5] + v[2] * t[8] + t[11],
        ];
        assert!((out[0] - 6000.0).abs() < 1e-2);
        assert!((out[1] - -5000.0).abs() < 1e-2);
        assert!((out[2] - 7000.0).abs() < 1e-2);

        // Mirrored part: det(wm) < 0 -> mirrored object uses -x and item transform stays positive-det!
        let wm_mir = Mat4::from_scale_rotation_translation(
            Vec3::new(-1.5, 2.0, 3.0),
            Quat::from_rotation_z(0.4),
            Vec3::new(0.5, -1.0, 2.0),
        );
        assert!(wm_mir.determinant() < 0.0);
        let tm = world_to_3mf_transform(wm_mir, true);
        let det3 = tm[0] * (tm[4] * tm[8] - tm[5] * tm[7])
            - tm[1] * (tm[3] * tm[8] - tm[5] * tm[6])
            + tm[2] * (tm[3] * tm[7] - tm[4] * tm[6]);
        assert!(det3 > 0.0, "3MF item transform must keep positive det, got {det3}");

        let vm = [-p_local.x * 1000.0, -p_local.z * 1000.0, p_local.y * 1000.0];
        let out_m = [
            vm[0] * tm[0] + vm[1] * tm[3] + vm[2] * tm[6] + tm[9],
            vm[0] * tm[1] + vm[1] * tm[4] + vm[2] * tm[7] + tm[10],
            vm[0] * tm[2] + vm[1] * tm[5] + vm[2] * tm[8] + tm[11],
        ];
        let expected_w = wm_mir.transform_point3(p_local);
        let expected_3mf = [expected_w.x * 1000.0, -expected_w.z * 1000.0, expected_w.y * 1000.0];
        for i in 0..3 {
            assert!((out_m[i] - expected_3mf[i]).abs() < 1e-1);
        }
    }

    #[test]
    fn threemf_deduplicates_shared_mesh_instances_and_encodes_srgb_colors() {
        let mut scene = Scene::new_empty("BoltArray");
        let mut mid_grey = PbrMaterial::default_clay(MaterialId(0), "MidGrey");
        mid_grey.base_color = [0.214_041_14, 0.214_041_14, 0.214_041_14, 1.0];
        let mat_id = scene.add_material(mid_grey);

        let e0 = scene.create_primitive_entity(
            "Bolt_0",
            PrimitiveSpec::Cylinder {
                radius: 0.02,
                height: 0.1,
                segments: 16,
            },
            Transform::from_translation(Vec3::new(0.0, 0.05, 0.0)),
            Some(mat_id),
            vec![],
        );
        let template = scene.entities[&e0].clone();

        for i in 1..20 {
            let mut ent = template.clone();
            ent.id = scene.alloc_entity_id();
            ent.name = format!("Bolt_{i}");
            ent.transform = Transform::from_translation(Vec3::new(i as f32 * 0.1, 0.05, 0.0));
            ent.transform.rotation = Quat::from_rotation_y(i as f32 * 0.2);
            scene.entities.insert(ent.id, ent);
        }
        // Plus 1 negatively-scaled mirrored bolt sharing the exact same MeshId
        let mut mir_ent = template;
        mir_ent.id = scene.alloc_entity_id();
        mir_ent.name = "Bolt_Mirrored".into();
        mir_ent.transform = Transform::from_translation(Vec3::new(0.0, 0.05, 0.5));
        mir_ent.transform.scale = Vec3::new(-1.0, 1.0, 1.0);
        scene.entities.insert(mir_ent.id, mir_ent);

        let bytes = export_3mf_bytes(&scene).expect("export 3mf");
        let xml = extract_zip_entry(&bytes, "3D/3dmodel.model");

        // Linear 0.214041 -> exact IEC sRGB 0.50 -> #808080FF (not dark #373737FF!)
        assert!(
            xml.contains(r##"name="MidGrey" displaycolor="#808080FF""##),
            "expected IEC sRGB #808080FF in basematerials"
        );
        // 20 normal bolts share 1 <object>, 1 mirrored bolt gets 1 mirrored <object> = 2 total!
        assert_eq!(xml.matches("<object ").count(), 2);
        assert_eq!(xml.matches("<item ").count(), 21);
        assert!(xml.contains("transform="), "non-identity instances must carry 3MF transform");
    }

    #[test]
    fn threemf_vertex_color_colorgroup_and_full_import_roundtrip() {
        let mut scene = Scene::new_empty("MultiColor3MF");
        let mut white_mat = PbrMaterial::default_clay(MaterialId(0), "PureWhite");
        white_mat.base_color = [1.0, 1.0, 1.0, 1.0];
        let white_id = scene.add_material(white_mat);

        // Build a 2-triangle quad with distinct per-vertex linear RGB colors (red, green, blue, yellow)
        let mut v0 = Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO);
        let mut v1 = Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO);
        let mut v2 = Vertex::new(Vec3::new(1.0, 0.0, 1.0), Vec3::Y, Vec2::ZERO);
        let mut v3 = Vertex::new(Vec3::new(0.0, 0.0, 1.0), Vec3::Y, Vec2::ZERO);
        v0.color = [1.0, 0.0, 0.0, 1.0];
        v1.color = [0.0, 1.0, 0.0, 1.0];
        v2.color = [0.0, 0.0, 1.0, 1.0];
        v3.color = [1.0, 1.0, 0.0, 1.0];
        let mesh = TriMesh::from_parts(vec![v0, v1, v2, v3], vec![0, 1, 2, 0, 2, 3]);
        let mid = scene.add_mesh("ColorQuad", mesh);

        let e1 = scene.alloc_entity_id();
        scene.entities.insert(
            e1,
            Entity {
                id: e1,
                name: "ColorQuad_A".into(),
                parent: None,
                transform: Transform {
                    translation: Vec3::new(2.0, 0.5, -1.0),
                    rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                    scale: Vec3::ONE,
                },
                mesh_id: Some(mid),
                material_id: Some(white_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Default::default(),
            },
        );
        // Second instance sharing the exact same mesh at a translated location
        let mut e2_ent = scene.entities[&e1].clone();
        e2_ent.id = scene.alloc_entity_id();
        e2_ent.name = "ColorQuad_B".into();
        e2_ent.transform = Transform::from_translation(Vec3::new(-3.0, 1.0, 0.0));
        scene.entities.insert(e2_ent.id, e2_ent);

        let bytes = export_3mf_bytes(&scene).expect("export 3mf with colorgroup");
        let xml = extract_zip_entry(&bytes, "3D/3dmodel.model");
        assert!(
            xml.contains(r#"xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02""#),
            "vertex-colored 3MF must declare Materials Extension namespace"
        );
        assert!(xml.contains("<m:colorgroup "), "expected <m:colorgroup>");
        assert!(xml.contains("<m:color color=\"#FF0000FF\"/>"), "expected red colorgroup entry");
        assert!(xml.contains("p2="), "gradient triangle must emit p1/p2/p3 indices");

        // Full round-trip back into a clean Scene!
        let mut imported = Scene::new_empty("Imported");
        let ids = import_3mf_bytes(&mut imported, &bytes, "Roundtrip").expect("import 3mf");
        assert_eq!(ids.len(), 2, "expected 2 instanced entities back from 3MF");
        // Both instances share the same MeshId because both transforms are clean rigid transforms
        let m0 = imported.entities[&ids[0]].mesh_id.unwrap();
        let m1 = imported.entities[&ids[1]].mesh_id.unwrap();
        assert_eq!(m0, m1, "instanced 3MF items must share a single MeshId");

        // Verify per-vertex COLOR_0 round-tripped cleanly
        let verts = &imported.meshes[&m0].mesh.vertices;
        assert!(verts.iter().any(|v| v.color[0] > 0.99 && v.color[1] < 0.01 && v.color[2] < 0.01));
        assert!(verts.iter().any(|v| v.color[0] < 0.01 && v.color[1] > 0.99 && v.color[2] < 0.01));
        assert!(verts.iter().any(|v| v.color[0] < 0.01 && v.color[1] < 0.01 && v.color[2] > 0.99));
        assert!(verts.iter().any(|v| v.color[0] > 0.99 && v.color[1] > 0.99 && v.color[2] < 0.01));

        // Verify world-space translation & rotation round-trip on instance 0
        let wm0 = imported.world_matrix(ids[0]);
        let p_origin = wm0.transform_point3(Vec3::ZERO);
        assert!((p_origin - Vec3::new(2.0, 0.5, -1.0)).length() < 1e-3);
        let p_x = wm0.transform_point3(Vec3::X);
        // Rotated +90 deg around Y maps (1,0,0) -> (0,0,-1), plus (2, 0.5, -1) = (2, 0.5, -2)
        assert!((p_x - Vec3::new(2.0, 0.5, -2.0)).length() < 1e-3);
    }
}
