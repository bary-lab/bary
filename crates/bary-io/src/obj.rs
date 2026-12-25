//! Hardened Wavefront `.obj` Importer & Exporter.
//! Supports negative relative vertex/UV/normal indices (`f -1 -2 -3`), concave/convex N-gons
//! via ear-clipping triangulation, automatic normal reconstruction when normals are missing,
//! and zero-panic handling of malformed lines / NaN coordinates / out-of-bounds indices.

use crate::IoError;
use crate::triangulate::triangulate_polygon_ear_clip;
use bary_geo::{TriMesh, Vertex};
use bary_math::{Transform, Vec2, Vec3};
use bary_scene::{Entity, EntityId, Scene};
use std::fmt::Write as _;
use std::path::Path;

/// Import a Wavefront `.obj` file from disk into `scene`, returning created entity IDs.
pub fn import_obj(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    let content = std::fs::read_to_string(path)?;
    let default_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ImportedOBJ");
    import_obj_str(scene, &content, default_name)
}

/// Import Wavefront `.obj` text directly from memory into `scene`.
/// Guaranteed zero panics on malformed lines, invalid indices, or non-finite values.
pub fn import_obj_str(
    scene: &mut Scene,
    content: &str,
    default_name: &str,
) -> Result<Vec<EntityId>, IoError> {
    let mut positions: Vec<Vec3> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();

    struct ObjGroup {
        name: String,
        verts: Vec<Vertex>,
        indices: Vec<u32>,
        all_have_normals: bool,
    }

    let mut groups: Vec<ObjGroup> = Vec::new();
    let mut cur_name = if default_name.is_empty() {
        "ImportedOBJ".to_string()
    } else {
        default_name.to_string()
    };
    let mut cur_verts: Vec<Vertex> = Vec::new();
    let mut cur_indices: Vec<u32> = Vec::new();
    let mut cur_all_have_normals = true;

    let flush_group = |groups: &mut Vec<ObjGroup>,
                       name: &str,
                       verts: &mut Vec<Vertex>,
                       indices: &mut Vec<u32>,
                       all_have_normals: &mut bool| {
        if !indices.is_empty() {
            groups.push(ObjGroup {
                name: name.to_string(),
                verts: std::mem::take(verts),
                indices: std::mem::take(indices),
                all_have_normals: *all_have_normals,
            });
        }
        *all_have_normals = true;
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
                flush_group(
                    &mut groups,
                    &cur_name,
                    &mut cur_verts,
                    &mut cur_indices,
                    &mut cur_all_have_normals,
                );
                if let Some(n) = parts.next() {
                    cur_name = n.to_string();
                }
            }
            "v" => {
                let Some(x) = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                else {
                    positions.push(Vec3::ZERO);
                    continue;
                };
                let y = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let z = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                positions.push(Vec3::new(x, y, z));
            }
            "vn" => {
                let x = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let y = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.0);
                let z = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                normals.push(Vec3::new(x, y, z).normalize_or(Vec3::Y));
            }
            "vt" => {
                let u = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let v = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                uvs.push(Vec2::new(u, v));
            }
            "f" => {
                let mut face_verts: Vec<u32> = Vec::new();
                let mut face_positions: Vec<Vec3> = Vec::new();
                for token in parts {
                    let mut comps = token.split('/');
                    let vi = parse_obj_index(comps.next(), positions.len());
                    let ti = parse_obj_index(comps.next(), uvs.len());
                    let ni = parse_obj_index(comps.next(), normals.len());
                    if let Some(p_idx) = vi {
                        let p = positions[p_idx];
                        let uv = ti.map(|i| uvs[i]).unwrap_or(Vec2::ZERO);
                        let n = match ni {
                            Some(i) => normals[i],
                            None => {
                                cur_all_have_normals = false;
                                Vec3::Y
                            }
                        };
                        let idx = cur_verts.len() as u32;
                        cur_verts.push(Vertex::new(p, n, uv));
                        face_verts.push(idx);
                        face_positions.push(p);
                    }
                }
                if face_verts.len() == 3 {
                    cur_indices.extend_from_slice(&[face_verts[0], face_verts[1], face_verts[2]]);
                } else if face_verts.len() > 3 {
                    let local_ring: Vec<usize> = (0..face_positions.len()).collect();
                    for tri in triangulate_polygon_ear_clip(&face_positions, &local_ring) {
                        cur_indices.extend_from_slice(&[
                            face_verts[tri[0]],
                            face_verts[tri[1]],
                            face_verts[tri[2]],
                        ]);
                    }
                }
            }
            _ => {}
        }
    }
    flush_group(
        &mut groups,
        &cur_name,
        &mut cur_verts,
        &mut cur_indices,
        &mut cur_all_have_normals,
    );

    let default_mat = scene.materials.keys().next().copied();
    let mut created = Vec::new();
    for group in groups {
        let mut mesh = TriMesh::from_parts(group.verts, group.indices);
        if !group.all_have_normals {
            mesh.recompute_normals();
        }
        let mesh_id = scene.add_mesh(format!("{}_Mesh", group.name), mesh);
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: group.name,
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
    let idx: i64 = s.parse().ok()?;
    if idx > 0 {
        let u = usize::try_from(idx - 1).ok()?;
        (u < len).then_some(u)
    } else if idx < 0 {
        let len_i64 = i64::try_from(len).ok()?;
        let resolved = len_i64.checked_add(idx)?;
        let u = usize::try_from(resolved).ok()?;
        (u < len).then_some(u)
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
        let Some(asset) = scene.meshes.get(&mid) else {
            continue;
        };
        let world_mesh = asset.mesh.transformed(scene.world_matrix(eid));
        let _ = writeln!(out, "o {}", ent.name.replace(' ', "_"));
        for v in &world_mesh.vertices {
            let px = if v.position[0].is_finite() { v.position[0] } else { 0.0 };
            let py = if v.position[1].is_finite() { v.position[1] } else { 0.0 };
            let pz = if v.position[2].is_finite() { v.position[2] } else { 0.0 };
            let _ = writeln!(out, "v {px:.6} {py:.6} {pz:.6}");
        }
        for v in &world_mesh.vertices {
            let u = if v.uv[0].is_finite() { v.uv[0] } else { 0.0 };
            let w = if v.uv[1].is_finite() { v.uv[1] } else { 0.0 };
            let _ = writeln!(out, "vt {u:.6} {w:.6}");
        }
        for v in &world_mesh.vertices {
            let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y);
            let _ = writeln!(out, "vn {:.6} {:.6} {:.6}", n.x, n.y, n.z);
        }
        for tri in world_mesh.indices.chunks_exact(3) {
            let a = tri[0] + v_offset;
            let b = tri[1] + v_offset;
            let c = tri[2] + v_offset;
            let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
        v_offset += world_mesh.vertices.len() as u32;
    }

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out)?;
    Ok(())
}
