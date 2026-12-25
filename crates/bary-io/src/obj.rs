use bary_geo::{TriMesh, Vertex};
use bary_math::{Transform, Vec2, Vec3};
use bary_scene::{Entity, EntityId, Scene};
use std::fmt::Write as _;
use std::path::Path;
use crate::IoError;

/// Import a Wavefront `.obj` file into `scene`, returning created entity IDs.
pub fn import_obj(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    let content = std::fs::read_to_string(path)?;
    let mut positions: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();

    let mut groups: Vec<(String, Vec<Vertex>, Vec<u32>)> = Vec::new();
    let mut cur_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ImportedOBJ")
        .to_string();
    let mut cur_verts: Vec<Vertex> = Vec::new();
    let mut cur_indices: Vec<u32> = Vec::new();

    let flush_group =
        |groups: &mut Vec<(String, Vec<Vertex>, Vec<u32>)>,
         name: &str,
         verts: &mut Vec<Vertex>,
         indices: &mut Vec<u32>| {
            if !indices.is_empty() {
                groups.push((
                    name.to_string(),
                    std::mem::take(verts),
                    std::mem::take(indices),
                ));
            }
        };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(tag) = parts.next() else { continue };
        match tag {
            "o" | "g" => {
                flush_group(&mut groups, &cur_name, &mut cur_verts, &mut cur_indices);
                if let Some(n) = parts.next() {
                    cur_name = n.to_string();
                }
            }
            "v" => {
                let x: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let y: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let z: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                positions.push(Vec3::new(x, y, z));
            }
            "vn" => {
                let x: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let y: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1.0);
                let z: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                normals.push(Vec3::new(x, y, z).normalize_or(Vec3::Y));
            }
            "vt" => {
                let u: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let v: f32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                uvs.push(Vec2::new(u, v));
            }
            "f" => {
                let mut face_verts = Vec::new();
                for token in parts {
                    let mut comps = token.split('/');
                    let vi = parse_obj_index(comps.next(), positions.len());
                    let ti = parse_obj_index(comps.next(), uvs.len());
                    let ni = parse_obj_index(comps.next(), normals.len());
                    if let Some(p_idx) = vi {
                        let p = positions[p_idx];
                        let uv = ti.map(|i| uvs[i]).unwrap_or(Vec2::ZERO);
                        let n = ni.map(|i| normals[i]).unwrap_or(Vec3::ZERO);
                        let idx = cur_verts.len() as u32;
                        cur_verts.push(Vertex::new(p, n, uv));
                        face_verts.push(idx);
                    }
                }
                if face_verts.len() >= 3 {
                    for k in 1..(face_verts.len() - 1) {
                        cur_indices.extend_from_slice(&[
                            face_verts[0],
                            face_verts[k],
                            face_verts[k + 1],
                        ]);
                    }
                }
            }
            _ => {}
        }
    }
    flush_group(&mut groups, &cur_name, &mut cur_verts, &mut cur_indices);

    let default_mat = scene.materials.keys().next().copied();
    let mut created = Vec::new();
    for (name, verts, indices) in groups {
        let needs_normals = verts.iter().all(|v| Vec3::from_array(v.normal).length_squared() < 0.01);
        let mut mesh = TriMesh::from_parts(verts, indices);
        if needs_normals {
            mesh.recompute_normals();
        }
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
                material_id: default_mat,
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec!["imported".into(), "obj".into()],
                metadata: serde_json::Value::Null,
            },
        );
        created.push(eid);
    }
    scene.bump_version();
    Ok(created)
}

fn parse_obj_index(token: Option<&str>, len: usize) -> Option<usize> {
    let s = token?.trim();
    if s.is_empty() {
        return None;
    }
    let idx: isize = s.parse().ok()?;
    if idx > 0 {
        let u = (idx - 1) as usize;
        (u < len).then_some(u)
    } else if idx < 0 {
        let u = len as isize + idx;
        (u >= 0 && (u as usize) < len).then_some(u as usize)
    } else {
        None
    }
}

/// Export all visible meshes in `scene` to a Wavefront `.obj` file (in world space).
pub fn export_obj(scene: &Scene, path: &Path) -> Result<(), IoError> {
    let mut out = String::from("# Exported by Bary Studio\n");
    let mut v_offset = 1u32;

    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(mid) = ent.mesh_id else { continue };
        let Some(asset) = scene.meshes.get(&mid) else { continue };
        let world_mesh = asset.mesh.transformed(scene.world_matrix(eid));
        let _ = writeln!(out, "o {}", ent.name.replace(' ', "_"));
        for v in &world_mesh.vertices {
            let _ = writeln!(out, "v {:.6} {:.6} {:.6}", v.position[0], v.position[1], v.position[2]);
        }
        for v in &world_mesh.vertices {
            let _ = writeln!(out, "vt {:.6} {:.6}", v.uv[0], v.uv[1]);
        }
        for v in &world_mesh.vertices {
            let _ = writeln!(out, "vn {:.6} {:.6} {:.6}", v.normal[0], v.normal[1], v.normal[2]);
        }
        for tri in world_mesh.indices.chunks_exact(3) {
            let a = tri[0] + v_offset;
            let b = tri[1] + v_offset;
            let c = tri[2] + v_offset;
            let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
        v_offset += world_mesh.vertices.len() as u32;
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, out)?;
    Ok(())
}
