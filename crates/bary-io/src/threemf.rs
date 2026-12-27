//! 3MF (3D Manufacturing Format, Core Spec 1.2.3) exporter with zero external ZIP dependencies.
//! Produces compressed OPC/ZIP `.3mf` packages with per-entity meshes and sRGB base materials,
//! directly readable by Bambu Studio, PrusaSlicer, OrcaSlicer, Cura, and Microsoft 3D Builder.

use crate::IoError;
use bary_scene::Scene;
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

#[inline(never)]
fn lin_to_srgb_u8(v: f32) -> u8 {
    let c = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Write Bary linear RGBA color as 3MF Core Spec §5.1.1 sRGB `#RRGGBBAA` directly into `out`.
fn write_hex_rgba(out: &mut String, c: [f32; 4]) {
    let r = lin_to_srgb_u8(c[0]);
    let g = lin_to_srgb_u8(c[1]);
    let b = lin_to_srgb_u8(c[2]);
    let a = (if c[3].is_finite() { c[3].clamp(0.0, 1.0) } else { 1.0 } * 255.0).round() as u8;
    let _ = write!(out, "#{r:02X}{g:02X}{b:02X}{a:02X}");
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
/// referenced via 3MF Core Spec `<item objectid="..." transform="..."/>` instances.
#[inline(never)]
pub fn export_3mf_bytes(scene: &Scene) -> Result<Vec<u8>, IoError> {
    let mut xml = String::with_capacity(32 * 1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n",
    );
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
            obj_id = next_obj_id;
            next_obj_id += 1;
            obj_cache.extend_from_slice(&[mid.0, tag, u64::from(obj_id)]);

            let obj_name = if asset.name.is_empty() { &ent.name } else { &asset.name };
            let _ = writeln!(
                xml,
                "    <object id=\"{obj_id}\" name=\"{}\" type=\"model\" pid=\"1\" pindex=\"{pindex}\">",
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
                    let _ = writeln!(
                        xml,
                        "          <triangle v1=\"{}\" v2=\"{v2}\" v3=\"{v3}\"/>",
                        tri[0]
                    );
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
}
