//! Binary & ASCII STL (Stereolithography) importer & exporter for 3D printing and CAD workflows
//! (Bambu Studio, PrusaSlicer, Cura, SolidWorks, FreeCAD).

use crate::IoError;
use bary_geo::{TriMesh, Vertex};
use bary_math::{Transform, Vec2, Vec3};
use bary_scene::{Entity, EntityId, MaterialId, PbrMaterial, Scene};
use std::path::Path;

type StlTriangle = ([f32; 3], [f32; 3], [f32; 3], [f32; 3]);

/// Export all visible scene geometry as a compact IEEE-754 little-endian Binary STL byte buffer.
pub fn export_stl_bytes(scene: &Scene) -> Vec<u8> {
    let mut tris: Vec<StlTriangle> = Vec::new();

    let mut entity_ids: Vec<EntityId> = scene.entities.keys().copied().collect();
    entity_ids.sort_by_key(|id| id.0);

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
        let v_len = world_mesh.vertices.len();
        for tri in world_mesh.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= v_len || i1 >= v_len || i2 >= v_len {
                continue;
            }
            let p0 = world_mesh.vertices[i0].pos();
            let p1 = world_mesh.vertices[i1].pos();
            let p2 = world_mesh.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            let raw_n = (p1 - p0).cross(p2 - p0);
            let n = if raw_n.length_squared() > 1e-18 {
                raw_n.normalize()
            } else {
                Vec3::Y
            };
            tris.push((n.to_array(), p0.to_array(), p1.to_array(), p2.to_array()));
        }
    }

    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    let mut header = [0u8; 80];
    let banner = b"Bary Studio Binary STL (Right-Handed Y-Up, Meters)";
    header[..banner.len()].copy_from_slice(banner);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());

    for (n, p0, p1, p2) in tris {
        for v in [n, p0, p1, p2] {
            for c in v {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// Export all visible scene geometry to a Binary `.stl` file on disk.
pub fn export_stl(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = export_stl_bytes(scene);
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Import a Binary or ASCII `.stl` file into the scene as a welded watertight mesh entity.
pub fn import_stl(scene: &mut Scene, path: impl AsRef<Path>) -> Result<Vec<EntityId>, IoError> {
    let path = path.as_ref();
    let bytes = std::fs::read(path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("StlMesh")
        .to_string();

    let mut mesh = parse_stl_bytes(&bytes)?;
    mesh.weld_vertices(1e-5);
    mesh.recompute_normals();

    let mat_id = scene.add_material(PbrMaterial::default_clay(
        MaterialId(0),
        format!("{name}_Mat"),
    ));
    let mesh_id = scene.add_mesh(format!("{name}_Mesh"), mesh);
    let eid = scene.alloc_entity_id();
    scene.entities.insert(
        eid,
        Entity {
            id: eid,
            name,
            parent: None,
            transform: Transform::IDENTITY,
            mesh_id: Some(mesh_id),
            material_id: Some(mat_id),
            primitive: None,
            geo_node_graph: None,
            rig: None,
            rigid_body: None,
            cloth: None,
            visible: true,
            locked: false,
            tags: vec!["imported_stl".to_string()],
            metadata: Default::default(),
        },
    );
    scene.bump_version();
    Ok(vec![eid])
}

fn parse_stl_bytes(bytes: &[u8]) -> Result<TriMesh, IoError> {
    // Check binary STL exact byte-size formula first: 80-byte header + 4-byte u32 count + count * 50 bytes.
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if let Some(expected) = count.checked_mul(50).and_then(|n| n.checked_add(84))
            && expected == bytes.len()
        {
            return parse_binary_stl(&bytes[84..], count);
        }
    }
    // Fallback to ASCII STL
    if let Ok(text) = std::str::from_utf8(bytes)
        && text.trim_start().starts_with("solid")
    {
        return parse_ascii_stl(text);
    }
    Err(IoError::UnsupportedFormat(
        "invalid or corrupted STL payload".to_string(),
    ))
}

fn read_vec3_le(chunk: &[u8]) -> Vec3 {
    let x = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    let y = f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
    let z = f32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);
    Vec3::new(x, y, z)
}

fn parse_binary_stl(body: &[u8], count: usize) -> Result<TriMesh, IoError> {
    let mut mesh = TriMesh::new();
    mesh.vertices.reserve(count * 3);
    mesh.indices.reserve(count * 3);
    for t in 0..count {
        let rec = &body[t * 50..(t + 1) * 50];
        let mut n = read_vec3_le(&rec[0..12]);
        let p0 = read_vec3_le(&rec[12..24]);
        let p1 = read_vec3_le(&rec[24..36]);
        let p2 = read_vec3_le(&rec[36..48]);
        if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
            continue;
        }
        if !n.is_finite() || n.length_squared() < 1e-12 {
            let gn = (p1 - p0).cross(p2 - p0);
            n = if gn.length_squared() > 1e-18 {
                gn.normalize()
            } else {
                Vec3::Y
            };
        }
        let base = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex::new(p0, n, Vec2::ZERO));
        mesh.vertices.push(Vertex::new(p1, n, Vec2::X));
        mesh.vertices.push(Vertex::new(p2, n, Vec2::Y));
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }
    mesh.bump_generation();
    Ok(mesh)
}

fn parse_ascii_stl(text: &str) -> Result<TriMesh, IoError> {
    let mut mesh = TriMesh::new();
    let mut tri_pts: Vec<Vec3> = Vec::with_capacity(3);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("vertex") {
            let mut it = rest.split_whitespace();
            if let (Some(xs), Some(ys), Some(zs)) = (it.next(), it.next(), it.next())
                && let (Ok(x), Ok(y), Ok(z)) =
                    (xs.parse::<f32>(), ys.parse::<f32>(), zs.parse::<f32>())
            {
                let p = Vec3::new(x, y, z);
                if p.is_finite() {
                    tri_pts.push(p);
                }
            }
            if tri_pts.len() == 3 {
                let (p0, p1, p2) = (tri_pts[0], tri_pts[1], tri_pts[2]);
                let gn = (p1 - p0).cross(p2 - p0);
                let n = if gn.length_squared() > 1e-18 {
                    gn.normalize()
                } else {
                    Vec3::Y
                };
                let base = mesh.vertices.len() as u32;
                mesh.vertices.push(Vertex::new(p0, n, Vec2::ZERO));
                mesh.vertices.push(Vertex::new(p1, n, Vec2::X));
                mesh.vertices.push(Vertex::new(p2, n, Vec2::Y));
                mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
                tri_pts.clear();
            }
        }
    }
    mesh.bump_generation();
    Ok(mesh)
}
