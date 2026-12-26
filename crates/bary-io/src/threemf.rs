//! 3MF (3D Manufacturing Format, Core Spec 1.2.3) exporter with zero external ZIP dependencies.
//! Produces compressed OPC/ZIP `.3mf` packages with per-entity meshes and sRGB base materials,
//! directly readable by Bambu Studio, PrusaSlicer, OrcaSlicer, Cura, and Microsoft 3D Builder.

use crate::IoError;
use bary_scene::{EntityId, MaterialId, Scene};
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write;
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

fn color_to_hex_rgba(c: [f32; 4]) -> String {
    let r = (c[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (c[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (c[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (c[3].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}

/// Build the compressed `.3mf` OPC ZIP archive in memory.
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

    // 1. Pack base materials (id = 1)
    let mut mat_ids: Vec<MaterialId> = scene.materials.keys().copied().collect();
    mat_ids.sort_by_key(|m| m.0);
    let mut mat_index_map: HashMap<MaterialId, usize> = HashMap::new();
    xml.push_str("    <basematerials id=\"1\">\n");
    xml.push_str("      <base name=\"Default\" displaycolor=\"#CCCCCCFF\"/>\n");
    for (idx, mid) in mat_ids.iter().enumerate() {
        if let Some(m) = scene.materials.get(mid) {
            mat_index_map.insert(*mid, idx + 1);
            let _ = writeln!(
                xml,
                "      <base name=\"{}\" displaycolor=\"{}\"/>",
                xml_escape(&m.name),
                color_to_hex_rgba(m.base_color)
            );
        }
    }
    xml.push_str("    </basematerials>\n");

    // 2. Pack each visible entity mesh as a 3MF object (scaled m -> mm for slicer compatibility, Z-up rotated!)
    let mut entity_ids: Vec<EntityId> = scene.entities.keys().copied().collect();
    entity_ids.sort_by_key(|e| e.0);

    let mut next_obj_id = 2u32;
    let mut build_ids: Vec<u32> = Vec::new();

    for eid in entity_ids {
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
        let world_mesh = asset.mesh.transformed(scene.world_matrix(eid));
        if world_mesh.vertices.is_empty() || world_mesh.indices.len() < 3 {
            continue;
        }

        let obj_id = next_obj_id;
        next_obj_id += 1;
        build_ids.push(obj_id);

        let pindex = ent
            .material_id
            .and_then(|id| mat_index_map.get(&id).copied())
            .unwrap_or(0);

        let _ = writeln!(
            xml,
            "    <object id=\"{obj_id}\" name=\"{}\" type=\"model\" pid=\"1\" pindex=\"{pindex}\">",
            xml_escape(&ent.name)
        );
        xml.push_str("      <mesh>\n        <vertices>\n");
        for v in &world_mesh.vertices {
            // Convert Bary meters Y-up -> standard 3MF millimeters Z-up (X, -Z, Y) * 1000
            let x = if v.position[0].is_finite() { v.position[0] * 1000.0 } else { 0.0 };
            let y = if v.position[2].is_finite() { -v.position[2] * 1000.0 } else { 0.0 };
            let z = if v.position[1].is_finite() { v.position[1] * 1000.0 } else { 0.0 };
            let _ = writeln!(xml, "          <vertex x=\"{x:.4}\" y=\"{y:.4}\" z=\"{z:.4}\"/>");
        }
        xml.push_str("        </vertices>\n        <triangles>\n");
        let v_len = world_mesh.vertices.len() as u32;
        for tri in world_mesh.indices.chunks_exact(3) {
            if tri[0] < v_len && tri[1] < v_len && tri[2] < v_len {
                let _ = writeln!(
                    xml,
                    "          <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
                    tri[0], tri[1], tri[2]
                );
            }
        }
        xml.push_str("        </triangles>\n      </mesh>\n    </object>\n");
    }

    xml.push_str("  </resources>\n  <build>\n");
    for oid in build_ids {
        let _ = writeln!(xml, "    <item objectid=\"{oid}\"/>");
    }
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
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = export_3mf_bytes(scene)?;
    std::fs::write(path, bytes)?;
    Ok(())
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
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw)?;
        let compressed = enc.finish()?;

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
