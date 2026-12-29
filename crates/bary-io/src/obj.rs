//! Hardened Wavefront `.obj` + PBR `.mtl` Importer & Exporter.
//! Supports negative relative vertex/UV/normal indices (`f -1 -2 -3`), concave/convex N-gons
//! via ear-clipping triangulation, automatic normal reconstruction when normals are missing,
//! multi-material `usemtl` splitting, full PBR `.mtl` (`Kd`, `Ke`, `Pr`/`Ns`, `Pm`, `Pc`, `Pcr`,
//! `Ps`, `Ni`, `d`/`Tr`, `Tf`, `illum`, plus `map_Kd`/`map_Ke`/`map_Bump` under `full-io`),
//! and zero-panic handling of malformed lines / NaN coordinates / out-of-bounds indices.

use crate::IoError;
use crate::triangulate::triangulate_polygon_ear_clip;
use bary_geo::{TriMesh, Vertex};
use bary_math::{Transform, Vec2, Vec3};
use bary_scene::{AlphaMode, Entity, EntityId, MaterialId, PbrMaterial, Scene};
use std::fmt::Write as _;
use std::path::Path;

/// Import a Wavefront `.obj` file (and any referenced `.mtl` libraries) from disk into `scene`.
pub fn import_obj(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    let content = std::fs::read_to_string(path)?;
    let default_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ImportedOBJ");
    import_obj_with_base_dir(scene, &content, default_name, path.parent())
}

/// Import Wavefront `.obj` text directly from memory into `scene`.
/// Guaranteed zero panics on malformed lines, invalid indices, or non-finite values.
pub fn import_obj_str(
    scene: &mut Scene,
    content: &str,
    default_name: &str,
) -> Result<Vec<EntityId>, IoError> {
    import_obj_with_base_dir(scene, content, default_name, None)
}

/// Import Wavefront `.obj` text with an optional base directory for resolving `mtllib` and textures.
pub fn import_obj_with_base_dir(
    scene: &mut Scene,
    content: &str,
    default_name: &str,
    base_dir: Option<&Path>,
) -> Result<Vec<EntityId>, IoError> {
    let mut positions: Vec<Vec3> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();
    let mut mtl_map: Vec<(String, MaterialId)> = Vec::new();

    struct ObjGroup {
        name: String,
        mat_name: Option<String>,
        verts: Vec<Vertex>,
        indices: Vec<u32>,
        all_have_normals: bool,
    }

    let mut groups: Vec<ObjGroup> = Vec::new();
    let mut cur_obj_name = if default_name.is_empty() {
        "ImportedOBJ".to_string()
    } else {
        default_name.to_string()
    };
    let mut cur_mat_name: Option<String> = None;
    let mut cur_verts: Vec<Vertex> = Vec::new();
    let mut cur_indices: Vec<u32> = Vec::new();
    let mut cur_all_have_normals = true;
    let mut obj_sub_split = false;

    let flush_group = |groups: &mut Vec<ObjGroup>,
                       obj_name: &str,
                       mat_name: &Option<String>,
                       sub_split: bool,
                       verts: &mut Vec<Vertex>,
                       indices: &mut Vec<u32>,
                       all_have_normals: &mut bool| {
        if !indices.is_empty() {
            let group_name = if sub_split {
                if let Some(m) = mat_name {
                    format!("{obj_name}_{m}")
                } else {
                    obj_name.to_string()
                }
            } else {
                obj_name.to_string()
            };
            groups.push(ObjGroup {
                name: group_name,
                mat_name: mat_name.clone(),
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
            "mtllib" => {
                if let Some(dir) = base_dir {
                    let rest = line[tag.len()..].trim();
                    if !rest.is_empty() {
                        let mtl_path = dir.join(rest);
                        if let Ok(mtl_text) = std::fs::read_to_string(&mtl_path) {
                            let parsed = parse_mtl_str(scene, &mtl_text, mtl_path.parent());
                            mtl_map.extend(parsed);
                        }
                    }
                }
            }
            "usemtl" => {
                let mname = line[tag.len()..].trim();
                let next_mat = (!mname.is_empty()).then(|| mname.to_string());
                if !cur_indices.is_empty() && cur_mat_name != next_mat {
                    flush_group(
                        &mut groups,
                        &cur_obj_name,
                        &cur_mat_name,
                        true,
                        &mut cur_verts,
                        &mut cur_indices,
                        &mut cur_all_have_normals,
                    );
                    obj_sub_split = true;
                }
                cur_mat_name = next_mat;
            }
            "o" | "g" => {
                flush_group(
                    &mut groups,
                    &cur_obj_name,
                    &cur_mat_name,
                    obj_sub_split,
                    &mut cur_verts,
                    &mut cur_indices,
                    &mut cur_all_have_normals,
                );
                obj_sub_split = false;
                if let Some(n) = parts.next() {
                    cur_obj_name = n.to_string();
                }
            }
            "v" => {
                let Some(x) = next_finite_opt(&mut parts) else {
                    positions.push(Vec3::ZERO);
                    colors.push([1.0; 4]);
                    continue;
                };
                let y = next_finite_opt(&mut parts).unwrap_or(0.0);
                let z = next_finite_opt(&mut parts).unwrap_or(0.0);
                positions.push(Vec3::new(x, y, z));
                // Standard Blender/ZBrush/MeshLab Wavefront OBJ vertex color extension (`v x y z r g b [a]`)
                let col = if let (Some(r), Some(g), Some(b)) = (
                    next_finite_opt(&mut parts),
                    next_finite_opt(&mut parts),
                    next_finite_opt(&mut parts),
                ) {
                    let a = next_finite_opt(&mut parts).unwrap_or(1.0);
                    [
                        r.clamp(0.0, 1.0),
                        g.clamp(0.0, 1.0),
                        b.clamp(0.0, 1.0),
                        a.clamp(0.0, 1.0),
                    ]
                } else {
                    [1.0; 4]
                };
                colors.push(col);
            }
            "vn" => {
                let x = next_finite_opt(&mut parts).unwrap_or(0.0);
                let y = next_finite_opt(&mut parts).unwrap_or(1.0);
                let z = next_finite_opt(&mut parts).unwrap_or(0.0);
                normals.push(Vec3::new(x, y, z).normalize_or(Vec3::Y));
            }
            "vt" => {
                let u = next_finite_opt(&mut parts).unwrap_or(0.0);
                let v = next_finite_opt(&mut parts).unwrap_or(0.0);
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
                        let mut vert = Vertex::new(p, n, uv);
                        vert.color = colors[p_idx];
                        cur_verts.push(vert);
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
        &cur_obj_name,
        &cur_mat_name,
        obj_sub_split,
        &mut cur_verts,
        &mut cur_indices,
        &mut cur_all_have_normals,
    );

    let default_mat = scene.materials.keys().next().copied();
    let mut created = Vec::new();
    for group in groups {
        let mut mesh = TriMesh::from_parts(group.verts, group.indices);
        if !group.all_have_normals {
            bary_geo::compute_crease_normals(&mut mesh, 38.0);
        }
        let resolved_mat = group
            .mat_name
            .as_deref()
            .and_then(|name| {
                mtl_map
                    .iter()
                    .rev()
                    .find(|(k, _)| k == name)
                    .map(|&(_, id)| id)
            })
            .or(default_mat);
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
                material_id: resolved_mat,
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

#[inline(never)]
fn next_finite_opt(parts: &mut std::str::SplitWhitespace<'_>) -> Option<f32> {
    parts.next()?.parse::<f32>().ok().filter(|v| v.is_finite())
}

#[inline(never)]
fn next_rgb_opt(parts: &mut std::str::SplitWhitespace<'_>) -> Option<[f32; 3]> {
    let r = next_finite_opt(parts)?;
    let g = next_finite_opt(parts).unwrap_or(r);
    let b = next_finite_opt(parts).unwrap_or(g);
    Some([r, g, b])
}

/// Parse a Wavefront `.mtl` (standard + Blender PBR extensions) string into `scene.materials`.
/// Returns `(material_name, MaterialId)` pairs in declaration order; guaranteed zero panics.
#[inline(never)]
pub fn parse_mtl_str(
    scene: &mut Scene,
    content: &str,
    base_dir: Option<&Path>,
) -> Vec<(String, MaterialId)> {
    #[cfg(not(feature = "full-io"))]
    let _ = base_dir;

    let mut parsed: Vec<(String, MaterialId)> = Vec::new();
    let mut cur: Option<PbrMaterial> = None;
    let mut has_explicit_pr = false;
    let mut has_explicit_tf = false;
    #[cfg(feature = "full-io")]
    let mut cur_pr_img: Option<(u32, u32, Vec<u8>)> = None;
    #[cfg(feature = "full-io")]
    let mut cur_pm_img: Option<(u32, u32, Vec<u8>)> = None;

    let flush = |scene: &mut Scene,
                 parsed: &mut Vec<(String, MaterialId)>,
                 cur: &mut Option<PbrMaterial>,
                 #[cfg(feature = "full-io")] pr_img: &mut Option<(u32, u32, Vec<u8>)>,
                 #[cfg(feature = "full-io")] pm_img: &mut Option<(u32, u32, Vec<u8>)>| {
        #[allow(unused_mut)]
        if let Some(mut mat) = cur.take() {
            #[cfg(feature = "full-io")]
            {
                let pr_opt = pr_img.take();
                let pm_opt = pm_img.take();
                if pr_opt.is_some() || pm_opt.is_some() {
                    let tid = pack_mtl_pr_pm_texture(scene, &mat, pr_opt.as_ref(), pm_opt.as_ref());
                    mat.metallic_roughness_texture = Some(tid);
                }
            }
            let name = mat.name.clone();
            let id = scene.add_material(mat);
            parsed.push((name, id));
        }
    };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(tag) = parts.next() else { continue };
        if tag == "newmtl" {
            flush(
                scene,
                &mut parsed,
                &mut cur,
                #[cfg(feature = "full-io")]
                &mut cur_pr_img,
                #[cfg(feature = "full-io")]
                &mut cur_pm_img,
            );
            has_explicit_pr = false;
            has_explicit_tf = false;
            let name = line[tag.len()..].trim();
            let name = if name.is_empty() { "MtlMaterial" } else { name };
            cur = Some(PbrMaterial::default_clay(MaterialId(0), name));
            continue;
        }
        let Some(mat) = cur.as_mut() else { continue };
        match tag {
            "Kd" => {
                if let Some([r, g, b]) = next_rgb_opt(&mut parts) {
                    mat.base_color[0] = r.clamp(0.0, 1.0);
                    mat.base_color[1] = g.clamp(0.0, 1.0);
                    mat.base_color[2] = b.clamp(0.0, 1.0);
                }
            }
            "Ke" => {
                if let Some([r, g, b]) = next_rgb_opt(&mut parts) {
                    let r = r.max(0.0);
                    let g = g.max(0.0);
                    let b = b.max(0.0);
                    let peak = r.max(g).max(b);
                    if peak > 1.0 {
                        mat.emissive = [r / peak, g / peak, b / peak];
                        mat.emissive_strength = peak;
                    } else {
                        mat.emissive = [r, g, b];
                        mat.emissive_strength = 1.0;
                    }
                }
            }
            "Pr" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.roughness = v.clamp(0.01, 1.0);
                    has_explicit_pr = true;
                }
            }
            "Ns" => {
                if !has_explicit_pr
                    && let Some(ns) = next_finite_opt(&mut parts)
                {
                    mat.roughness = (2.0 / (ns.max(0.0) + 2.0)).sqrt().clamp(0.02, 1.0);
                }
            }
            "Pm" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.metallic = v.clamp(0.0, 1.0);
                }
            }
            "Pc" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.clearcoat = v.clamp(0.0, 1.0);
                }
            }
            "Pcr" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.clearcoat_roughness = v.clamp(0.01, 1.0);
                }
            }
            "Ps" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.sheen = v.clamp(0.0, 1.0);
                }
            }
            "Psr" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.sheen_roughness = v.clamp(0.0, 1.0);
                }
            }
            "aniso" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.anisotropy = v.clamp(0.0, 1.0);
                }
            }
            "anisor" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.anisotropy_rotation = v;
                }
            }
            "Psub" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.subsurface = v.clamp(0.0, 1.0);
                }
            }
            "Psubc" => {
                if let Some([r, g, b]) = next_rgb_opt(&mut parts) {
                    mat.subsurface_color = [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)];
                }
            }
            "Psubr" => {
                if let Some([r, g, b]) = next_rgb_opt(&mut parts) {
                    mat.subsurface_radius = [r.max(0.0), g.max(0.0), b.max(0.0)];
                }
            }
            "Ni" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    mat.ior = v.clamp(1.0, 3.0);
                }
            }
            "d" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    let a = v.clamp(0.0, 1.0);
                    mat.base_color[3] = a;
                    if a < 0.999 && !has_explicit_tf && mat.transmission < 0.01 {
                        mat.alpha_mode = AlphaMode::Blend;
                    }
                }
            }
            "Tr" => {
                if let Some(v) = next_finite_opt(&mut parts) {
                    let a = (1.0 - v).clamp(0.0, 1.0);
                    mat.base_color[3] = a;
                    if a < 0.999 && !has_explicit_tf && mat.transmission < 0.01 {
                        mat.alpha_mode = AlphaMode::Blend;
                    }
                }
            }
            "Tf" => {
                if let Some([r, g, b]) = next_rgb_opt(&mut parts) {
                    let t = ((r + g + b) / 3.0).clamp(0.0, 1.0);
                    if t > 0.01 && (mat.transmission > 0.01 || mat.base_color[3] < 0.999 || t < 0.999)
                    {
                        mat.transmission = t;
                        has_explicit_tf = true;
                        mat.alpha_mode = AlphaMode::Opaque;
                    }
                }
            }
            "illum" => {
                if let Some(mode) = parts.next().and_then(|s| s.parse::<u32>().ok())
                    && (mode == 6 || mode == 7)
                    && mat.transmission < 0.01
                    && mat.base_color[3] < 0.999
                {
                    mat.transmission = (1.0 - mat.base_color[3]).clamp(0.0, 1.0);
                    mat.alpha_mode = AlphaMode::Opaque;
                }
            }
            #[cfg(feature = "full-io")]
            "map_Kd" | "map_Ke" | "map_Bump" | "bump" | "norm" | "map_Kn" => {
                if let Some(dir) = base_dir {
                    let rest = line[tag.len()..].trim();
                    if matches!(tag, "map_Bump" | "bump" | "norm" | "map_Kn")
                        && let Some(bm) = extract_mtl_bump_scale(rest)
                    {
                        mat.normal_scale = bm;
                    }
                    if let Some(tex_rel) = extract_mtl_map_path(rest)
                        && let Some(tid) = load_mtl_texture(scene, &dir.join(tex_rel), tag == "map_Kd" || tag == "map_Ke")
                    {
                        match tag {
                            "map_Kd" => mat.albedo_texture = Some(tid),
                            "map_Ke" => mat.emissive_texture = Some(tid),
                            _ => mat.normal_texture = Some(tid),
                        }
                    }
                }
            }
            #[cfg(feature = "full-io")]
            "map_Pr" | "map_Pm" => {
                if let Some(dir) = base_dir
                    && let Some(tex_rel) = extract_mtl_map_path(line[tag.len()..].trim())
                    && let Ok(img) = image::open(dir.join(tex_rel))
                {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    if w > 0 && h > 0 {
                        if tag == "map_Pr" {
                            cur_pr_img = Some((w, h, rgba.into_raw()));
                        } else {
                            cur_pm_img = Some((w, h, rgba.into_raw()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    flush(
        scene,
        &mut parsed,
        &mut cur,
        #[cfg(feature = "full-io")]
        &mut cur_pr_img,
        #[cfg(feature = "full-io")]
        &mut cur_pm_img,
    );
    parsed
}

#[cfg(feature = "full-io")]
fn extract_mtl_bump_scale(rest: &str) -> Option<f32> {
    let mut it = rest.split_whitespace();
    while let Some(tok) = it.next() {
        if tok == "-bm"
            && let Some(val) = it.next().and_then(|s| s.parse::<f32>().ok())
            && val.is_finite()
            && val >= 0.0
        {
            return Some(val.clamp(0.0, 10.0));
        }
    }
    None
}

#[cfg(feature = "full-io")]
#[inline(never)]
fn pack_mtl_pr_pm_texture(
    scene: &mut Scene,
    mat: &PbrMaterial,
    pr: Option<&(u32, u32, Vec<u8>)>,
    pm: Option<&(u32, u32, Vec<u8>)>,
) -> bary_scene::TextureId {
    let (w, h) = match (pr, pm) {
        (Some(a), Some(b)) => (a.0.max(b.0), a.1.max(b.1)),
        (Some(a), None) => (a.0, a.1),
        (None, Some(b)) => (b.0, b.1),
        (None, None) => (1, 1),
    };
    let def_r = (mat.roughness.clamp(0.02, 1.0) * 255.0).round() as u8;
    let def_m = (mat.metallic.clamp(0.0, 1.0) * 255.0).round() as u8;
    let sample_ch = |src: &(u32, u32, Vec<u8>), x: u32, y: u32, ch: usize| -> u8 {
        let sx = ((x as u64 * src.0 as u64) / w.max(1) as u64).min(src.0 as u64 - 1) as usize;
        let sy = ((y as u64 * src.1 as u64) / h.max(1) as u64).min(src.1 as u64 - 1) as usize;
        src.2[(sy * src.0 as usize + sx) * 4 + ch]
    };
    let mut pixels = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for y in 0..h {
        for x in 0..w {
            let rv = pr.map(|p| sample_ch(p, x, y, 1)).unwrap_or(def_r);
            let mv = pm.map(|p| sample_ch(p, x, y, 2)).unwrap_or(def_m);
            pixels.extend_from_slice(&[255, rv, mv, 255]);
        }
    }
    scene.add_texture(bary_scene::TextureData {
        id: bary_scene::TextureId(0),
        name: format!("{}_MR", mat.name),
        width: w,
        height: h,
        srgb: false,
        pixels,
        generation: 1,
    })
}

#[cfg(feature = "full-io")]
fn extract_mtl_map_path(rest: &str) -> Option<&str> {
    // Skip optional Wavefront map flags like `-bm 1.0`, `-s 1 1 1`, `-o 0 0 0` and grab the file path.
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.starts_with('-') {
            let skip = match tok {
                "-o" | "-s" | "-t" => 4,
                "-mm" => 3,
                "-bm" | "-blendu" | "-blendv" | "-boost" | "-cc" | "-clamp" | "-imfchan"
                | "-texres" => 2,
                _ => 1,
            };
            i += skip;
        } else {
            return Some(tok);
        }
    }
    None
}

#[cfg(feature = "full-io")]
fn load_mtl_texture(scene: &mut Scene, path: &Path, srgb: bool) -> Option<bary_scene::TextureId> {
    let img = image::open(path).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("mtl_tex")
        .to_string();
    Some(scene.add_texture(bary_scene::TextureData {
        id: bary_scene::TextureId(0),
        name,
        width,
        height,
        srgb,
        pixels: img.into_raw(),
        generation: 1,
    }))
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

fn sanitize_obj_ident(name: &str, fallback: &str) -> String {
    let mut s = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.' {
            s.push(ch);
        } else if ch.is_whitespace() {
            s.push('_');
        }
    }
    if s.is_empty() {
        fallback.to_string()
    } else {
        s
    }
}

#[inline(never)]
fn push_mtl_f1(out: &mut String, tag: &str, v: f32) {
    let _ = writeln!(out, "{tag} {v:.6}");
}

#[inline(never)]
fn push_mtl_f3(out: &mut String, tag: &str, a: f32, b: f32, c: f32) {
    let _ = writeln!(out, "{tag} {a:.6} {b:.6} {c:.6}");
}

#[cfg(feature = "full-io")]
#[inline(never)]
fn write_mtl_pbr_maps(
    scene: &Scene,
    m: &PbrMaterial,
    mtl_path: &Path,
    mtl: &mut String,
) -> Result<(), IoError> {
    let base_dir = mtl_path.parent().unwrap_or_else(|| Path::new(""));
    let write_png = |rel: &str, w: u32, h: u32, px: &[u8]| -> Result<(), IoError> {
        let dst = if base_dir.as_os_str().is_empty() {
            Path::new(rel).to_path_buf()
        } else {
            base_dir.join(rel)
        };
        if !dst.exists()
            && let Ok(png) = crate::png_enc::encode_rgba8_png(w, h, px)
        {
            crate::write_file_ensuring_parent(&dst, &png)?;
        }
        Ok(())
    };
    if let Some(tid) = m.albedo_texture
        && let Some(t) = scene.textures.get(&tid)
    {
        let rel = format!("textures/obj_tex_{}.png", tid.0);
        write_png(&rel, t.width, t.height, &t.pixels)?;
        let _ = writeln!(mtl, "map_Kd {rel}");
    }
    if let Some(tid) = m.normal_texture
        && let Some(t) = scene.textures.get(&tid)
    {
        let rel = format!("textures/obj_tex_{}.png", tid.0);
        write_png(&rel, t.width, t.height, &t.pixels)?;
        if (m.normal_scale - 1.0).abs() > 1e-4 {
            let _ = writeln!(mtl, "map_Bump -bm {:.4} {rel}", m.normal_scale.clamp(0.0, 10.0));
        } else {
            let _ = writeln!(mtl, "map_Bump {rel}");
        }
    }
    if let Some(tid) = m.emissive_texture
        && let Some(t) = scene.textures.get(&tid)
    {
        let rel = format!("textures/obj_tex_{}.png", tid.0);
        write_png(&rel, t.width, t.height, &t.pixels)?;
        let _ = writeln!(mtl, "map_Ke {rel}");
    }
    if let Some(tid) = m.metallic_roughness_texture
        && let Some(t) = scene.textures.get(&tid)
    {
        let mut pr_px = Vec::with_capacity(t.pixels.len());
        let mut pm_px = Vec::with_capacity(t.pixels.len());
        for px in t.pixels.chunks_exact(4) {
            pr_px.extend_from_slice(&[px[1], px[1], px[1], 255]);
            pm_px.extend_from_slice(&[px[2], px[2], px[2], 255]);
        }
        let pr_rel = format!("textures/obj_pr_{}.png", tid.0);
        let pm_rel = format!("textures/obj_pm_{}.png", tid.0);
        write_png(&pr_rel, t.width, t.height, &pr_px)?;
        write_png(&pm_rel, t.width, t.height, &pm_px)?;
        let _ = writeln!(mtl, "map_Pr {pr_rel}");
        let _ = writeln!(mtl, "map_Pm {pm_rel}");
    }
    Ok(())
}

/// Export all visible meshes in `scene` to a Wavefront `.obj` file + companion PBR `.mtl` library.
#[inline(never)]
pub fn export_obj(scene: &Scene, path: &Path) -> Result<(), IoError> {
    // 1. Collect unique materials used by visible entities (sorted `Vec` scan -> zero HashMap bloat)
    let mut used_mats: Vec<(MaterialId, String)> = Vec::new();
    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) || ent.mesh_id.is_none() {
            continue;
        }
        if let Some(mid) = ent.material_id
            && scene.materials.contains_key(&mid)
            && !used_mats.iter().any(|&(id, _)| id == mid)
        {
            let base = sanitize_obj_ident(&scene.materials[&mid].name, "Material");
            let mut unique = base.clone();
            let mut suffix = 2u32;
            while used_mats.iter().any(|(_, n)| n == &unique) {
                unique = format!("{base}_{suffix}");
                suffix += 1;
            }
            used_mats.push((mid, unique));
        }
    }

    let mut out = String::from("# Exported by Bary Studio\n");
    if !used_mats.is_empty() {
        let mtl_path = path.with_extension("mtl");
        if let Some(mtl_fname) = mtl_path.file_name().and_then(|s| s.to_str()) {
            let _ = writeln!(out, "mtllib {mtl_fname}");
        }
        let mut mtl = String::from("# Exported by Bary Studio (PBR Wavefront MTL)\n");
        for &(mid, ref mtl_name) in &used_mats {
            let m = &scene.materials[&mid];
            let r = m.roughness.clamp(0.01, 1.0);
            let ns = (2.0 / (r * r) - 2.0).clamp(0.0, 1000.0);
            let f0 = ((m.ior - 1.0) / (m.ior + 1.0)).powi(2).clamp(0.02, 1.0);
            let er = m.emissive[0] * m.emissive_strength;
            let eg = m.emissive[1] * m.emissive_strength;
            let eb = m.emissive[2] * m.emissive_strength;

            let _ = writeln!(mtl, "\nnewmtl {mtl_name}");
            push_mtl_f3(
                &mut mtl,
                "Kd",
                m.base_color[0].clamp(0.0, 1.0),
                m.base_color[1].clamp(0.0, 1.0),
                m.base_color[2].clamp(0.0, 1.0),
            );
            mtl.push_str("Ka 0.000000 0.000000 0.000000\n");
            push_mtl_f3(&mut mtl, "Ks", f0, f0, f0);
            push_mtl_f1(&mut mtl, "Ns", ns);
            push_mtl_f1(&mut mtl, "Pr", r);
            push_mtl_f1(&mut mtl, "Pm", m.metallic.clamp(0.0, 1.0));
            if m.clearcoat > 1e-4 {
                push_mtl_f1(&mut mtl, "Pc", m.clearcoat.clamp(0.0, 1.0));
                push_mtl_f1(&mut mtl, "Pcr", m.clearcoat_roughness.clamp(0.01, 1.0));
            }
            if m.sheen > 1e-4 {
                push_mtl_f1(&mut mtl, "Ps", m.sheen.clamp(0.0, 1.0));
                push_mtl_f1(&mut mtl, "Psr", m.sheen_roughness.clamp(0.0, 1.0));
            }
            if m.anisotropy > 1e-4 {
                push_mtl_f1(&mut mtl, "aniso", m.anisotropy.clamp(0.0, 1.0));
                if m.anisotropy_rotation.abs() > 1e-4 {
                    push_mtl_f1(&mut mtl, "anisor", m.anisotropy_rotation);
                }
            }
            if m.subsurface > 1e-4 {
                push_mtl_f1(&mut mtl, "Psub", m.subsurface.clamp(0.0, 1.0));
                push_mtl_f3(
                    &mut mtl,
                    "Psubc",
                    m.subsurface_color[0].clamp(0.0, 1.0),
                    m.subsurface_color[1].clamp(0.0, 1.0),
                    m.subsurface_color[2].clamp(0.0, 1.0),
                );
                push_mtl_f3(
                    &mut mtl,
                    "Psubr",
                    m.subsurface_radius[0].max(0.0),
                    m.subsurface_radius[1].max(0.0),
                    m.subsurface_radius[2].max(0.0),
                );
            }
            if er > 1e-5 || eg > 1e-5 || eb > 1e-5 {
                push_mtl_f3(&mut mtl, "Ke", er, eg, eb);
            }
            push_mtl_f1(&mut mtl, "Ni", m.ior.clamp(1.0, 3.0));
            if m.transmission > 0.01 {
                let tr = m.transmission.clamp(0.0, 1.0);
                push_mtl_f1(&mut mtl, "d", (1.0 - tr).clamp(0.0, 1.0));
                push_mtl_f3(&mut mtl, "Tf", tr, tr, tr);
                mtl.push_str("illum 7\n");
            } else {
                push_mtl_f1(&mut mtl, "d", m.base_color[3].clamp(0.0, 1.0));
                mtl.push_str("illum 2\n");
            }
            #[cfg(feature = "full-io")]
            write_mtl_pbr_maps(scene, m, &mtl_path, &mut mtl)?;
        }
        crate::write_file_ensuring_parent(&mtl_path, mtl.as_bytes())?;
    }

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
        if let Some(mat_id) = ent.material_id
            && let Some((_, mtl_name)) = used_mats.iter().find(|&&(id, _)| id == mat_id)
        {
            let _ = writeln!(out, "usemtl {mtl_name}");
        }
        let has_vcolors = world_mesh.vertices.iter().any(|v| {
            (v.color[0] - 1.0).abs() > 1e-4
                || (v.color[1] - 1.0).abs() > 1e-4
                || (v.color[2] - 1.0).abs() > 1e-4
        });
        for v in &world_mesh.vertices {
            let px = if v.position[0].is_finite() { v.position[0] } else { 0.0 };
            let py = if v.position[1].is_finite() { v.position[1] } else { 0.0 };
            let pz = if v.position[2].is_finite() { v.position[2] } else { 0.0 };
            if has_vcolors {
                let cr = if v.color[0].is_finite() { v.color[0].clamp(0.0, 1.0) } else { 1.0 };
                let cg = if v.color[1].is_finite() { v.color[1].clamp(0.0, 1.0) } else { 1.0 };
                let cb = if v.color[2].is_finite() { v.color[2].clamp(0.0, 1.0) } else { 1.0 };
                let _ = writeln!(out, "v {px:.6} {py:.6} {pz:.6} {cr:.6} {cg:.6} {cb:.6}");
            } else {
                push_mtl_f3(&mut out, "v", px, py, pz);
            }
        }
        for v in &world_mesh.vertices {
            let u = if v.uv[0].is_finite() { v.uv[0] } else { 0.0 };
            let w = if v.uv[1].is_finite() { v.uv[1] } else { 0.0 };
            let _ = writeln!(out, "vt {u:.6} {w:.6}");
        }
        for v in &world_mesh.vertices {
            let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y);
            push_mtl_f3(&mut out, "vn", n.x, n.y, n.z);
        }
        for tri in world_mesh.indices.chunks_exact(3) {
            let a = tri[0] + v_offset;
            let b = tri[1] + v_offset;
            let c = tri[2] + v_offset;
            let _ = writeln!(out, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
        v_offset += world_mesh.vertices.len() as u32;
    }

    crate::write_file_ensuring_parent(path, out.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;

    #[test]
    fn obj_mtl_pbr_roundtrip_and_multi_material_splitting() {
        let mut scene = Scene::new_empty("ObjMtlRoundtrip");
        let mut gold = PbrMaterial::default_clay(MaterialId(0), "Brushed Gold");
        gold.base_color = [0.95, 0.78, 0.35, 1.0];
        gold.metallic = 0.96;
        gold.roughness = 0.22;
        gold.anisotropy = 0.65;
        let gold_id = scene.add_material(gold);

        let mut neon = PbrMaterial::default_clay(MaterialId(0), "NeonSign");
        neon.base_color = [0.1, 0.1, 0.1, 1.0];
        neon.emissive = [0.2, 0.8, 1.0];
        neon.emissive_strength = 4.0;
        let neon_id = scene.add_material(neon);

        let mut glass = PbrMaterial::default_clay(MaterialId(0), "SapphireGlass");
        glass.base_color = [0.85, 0.92, 1.0, 1.0];
        glass.roughness = 0.04;
        glass.ior = 1.77;
        glass.transmission = 0.94;
        glass.clearcoat = 0.5;
        glass.clearcoat_roughness = 0.08;
        let glass_id = scene.add_material(glass);

        scene.create_primitive_entity(
            "GoldBar",
            PrimitiveSpec::Cube { size: [1.0, 0.5, 0.5] },
            Transform::from_translation(Vec3::new(-1.5, 0.25, 0.0)),
            Some(gold_id),
            vec![],
        );
        scene.create_primitive_entity(
            "NeonBar",
            PrimitiveSpec::Cube { size: [1.0, 0.5, 0.5] },
            Transform::from_translation(Vec3::new(0.0, 0.25, 0.0)),
            Some(neon_id),
            vec![],
        );
        scene.create_primitive_entity(
            "Crystal",
            PrimitiveSpec::Cube { size: [1.0, 0.5, 0.5] },
            Transform::from_translation(Vec3::new(1.5, 0.25, 0.0)),
            Some(glass_id),
            vec![],
        );

        let obj_path = std::env::temp_dir().join("bary_v258_pbr_mtl_test.obj");
        let mtl_path = obj_path.with_extension("mtl");
        export_obj(&scene, &obj_path).expect("export obj+mtl");
        assert!(mtl_path.exists(), "companion .mtl file must be written");

        let mut reimported = Scene::new_empty("Reimported");
        let ids = import_obj(&mut reimported, &obj_path).expect("import obj+mtl");
        let _ = std::fs::remove_file(&obj_path);
        let _ = std::fs::remove_file(&mtl_path);

        assert_eq!(ids.len(), 3);
        let mat_of = |name: &str| -> &PbrMaterial {
            let eid = reimported.find_entity_by_name(name).expect("entity exists");
            let mid = reimported.entities[&eid].material_id.expect("material bound");
            &reimported.materials[&mid]
        };

        let g = mat_of("GoldBar");
        assert!((g.base_color[0] - 0.95).abs() < 1e-3 && (g.metallic - 0.96).abs() < 1e-3);
        assert!((g.roughness - 0.22).abs() < 1e-3 && (g.anisotropy - 0.65).abs() < 1e-3);

        let n = mat_of("NeonBar");
        assert!((n.emissive_strength - 4.0).abs() < 1e-2 && (n.emissive[2] - 1.0).abs() < 1e-2);

        let gl = mat_of("Crystal");
        assert!((gl.ior - 1.77).abs() < 1e-3 && (gl.transmission - 0.94).abs() < 1e-2);
        assert!((gl.clearcoat - 0.5).abs() < 1e-3 && (gl.clearcoat_roughness - 0.08).abs() < 1e-3);

        // Verify single-object multi-material `usemtl` splitting & legacy Phong Ns + Tr fallback
        let mtl_dir = std::env::temp_dir().join("bary_v258_split_test");
        let _ = std::fs::create_dir_all(&mtl_dir);
        let split_mtl = mtl_dir.join("parts.mtl");
        let split_obj = mtl_dir.join("parts.obj");
        std::fs::write(
            &split_mtl,
            "newmtl RedPaint\nKd 0.9 0.1 0.1\nNs 100\n\nnewmtl TintSheet\nKd 0.2 0.8 0.9\nTr 0.6\n",
        )
        .unwrap();
        std::fs::write(
            &split_obj,
            "mtllib parts.mtl\no DualPart\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nusemtl RedPaint\nf 1 2 3\nusemtl TintSheet\nf 2 4 3\n",
        )
        .unwrap();
        let mut split_scene = Scene::new_empty("Split");
        let split_ids = import_obj(&mut split_scene, &split_obj).expect("import split obj");
        let _ = std::fs::remove_dir_all(&mtl_dir);
        assert_eq!(split_ids.len(), 2, "mid-object usemtl must split into 2 entities");
        let m0 = &split_scene.materials[&split_scene.entities[&split_ids[0]].material_id.unwrap()];
        let m1 = &split_scene.materials[&split_scene.entities[&split_ids[1]].material_id.unwrap()];
        assert!((m0.base_color[0] - 0.9).abs() < 1e-3 && m0.roughness < 0.25);
        assert!((m1.base_color[3] - 0.4).abs() < 1e-3 && m1.alpha_mode == AlphaMode::Blend);
    }

    #[cfg(feature = "full-io")]
    #[test]
    fn obj_mtl_full_pbr_texture_roundtrip_including_pr_pm_and_bump_scale() {
        let mut scene = Scene::new_empty("ObjTexScene");
        let alb_id = scene.add_texture(bary_scene::TextureData {
            id: bary_scene::TextureId(0),
            name: "WoodAlb".into(),
            width: 2,
            height: 2,
            srgb: true,
            pixels: [220, 140, 80, 255].repeat(4),
            generation: 1,
        });
        let nrm_id = scene.add_texture(bary_scene::TextureData {
            id: bary_scene::TextureId(0),
            name: "WoodNrm".into(),
            width: 2,
            height: 2,
            srgb: false,
            pixels: [128, 128, 255, 255].repeat(4),
            generation: 1,
        });
        let mr_id = scene.add_texture(bary_scene::TextureData {
            id: bary_scene::TextureId(0),
            name: "WoodMR".into(),
            width: 2,
            height: 2,
            srgb: false,
            pixels: [255, 64, 210, 255].repeat(4),
            generation: 1,
        });
        let em_id = scene.add_texture(bary_scene::TextureData {
            id: bary_scene::TextureId(0),
            name: "GlowEm".into(),
            width: 2,
            height: 2,
            srgb: true,
            pixels: [30, 210, 250, 255].repeat(4),
            generation: 1,
        });
        let mut mat = PbrMaterial::default_clay(MaterialId(0), "TexturedPanel");
        mat.albedo_texture = Some(alb_id);
        mat.normal_texture = Some(nrm_id);
        mat.normal_scale = 1.65;
        mat.metallic_roughness_texture = Some(mr_id);
        mat.emissive_texture = Some(em_id);
        let mid = scene.add_material(mat);
        scene.create_primitive_entity(
            "Panel",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::IDENTITY,
            Some(mid),
            vec![],
        );

        let dir = std::env::temp_dir().join("bary_v2554_obj_tex_test");
        let _ = std::fs::remove_dir_all(&dir);
        let obj_path = dir.join("panel.obj");
        export_obj(&scene, &obj_path).expect("export textured obj+mtl");

        let mtl_txt = std::fs::read_to_string(obj_path.with_extension("mtl")).unwrap();
        assert!(mtl_txt.contains("map_Kd textures/obj_tex_"));
        assert!(mtl_txt.contains("map_Bump -bm 1.6500 textures/obj_tex_"));
        assert!(mtl_txt.contains("map_Pr textures/obj_pr_"));
        assert!(mtl_txt.contains("map_Pm textures/obj_pm_"));
        assert!(mtl_txt.contains("map_Ke textures/obj_tex_"));

        let mut restored = Scene::new_empty("ObjTexRestored");
        let ids = import_obj(&mut restored, &obj_path).expect("import textured obj+mtl");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(ids.len(), 1);
        let rmat = &restored.materials[&restored.entities[&ids[0]].material_id.unwrap()];
        assert!((rmat.normal_scale - 1.65).abs() < 1e-3);
        let r_alb = &restored.textures[&rmat.albedo_texture.expect("albedo restored")];
        assert_eq!(&r_alb.pixels[0..4], &[220, 140, 80, 255]);
        assert!(rmat.normal_texture.is_some());
        let r_mr = &restored.textures[&rmat.metallic_roughness_texture.expect("MR packed from map_Pr + map_Pm")];
        assert_eq!((r_mr.pixels[1], r_mr.pixels[2], r_mr.srgb), (64, 210, false));
        let r_em = &restored.textures[&rmat.emissive_texture.expect("emissive restored")];
        assert_eq!(r_em.pixels[2], 250);
    }

    #[test]
    fn obj_mtl_vertex_colors_and_subsurface_roundtrip() {
        let mut scene = Scene::new_empty("ObjVColorSss");
        let mut jade = PbrMaterial::default_clay(MaterialId(0), "ImperialJade");
        jade.subsurface = 0.84;
        jade.subsurface_color = [0.24, 0.88, 0.44];
        jade.subsurface_radius = [0.35, 1.0, 0.42];
        let mid = scene.add_material(jade);

        let mut cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        for v in &mut cube.vertices {
            v.color = if v.position[1] > 0.0 {
                [0.15, 0.90, 0.45, 1.0]
            } else {
                [0.92, 0.22, 0.12, 1.0]
            };
        }
        let mesh_id = scene.add_mesh("ColoredJadeCube", cube);
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: "JadeSculpt".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(mesh_id),
                material_id: Some(mid),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: serde_json::Value::Null,
            },
        );

        let dir = std::env::temp_dir().join("bary_v2576_obj_vcolor_sss");
        let _ = std::fs::remove_dir_all(&dir);
        let obj_path = dir.join("jade.obj");
        export_obj(&scene, &obj_path).expect("export colored obj+mtl");

        let obj_txt = std::fs::read_to_string(&obj_path).unwrap();
        assert!(obj_txt.contains("0.150000 0.900000 0.450000"));
        let mtl_txt = std::fs::read_to_string(obj_path.with_extension("mtl")).unwrap();
        assert!(mtl_txt.contains("Psub 0.840000"));

        let mut restored = Scene::new_empty("ObjVColorRestored");
        let ids = import_obj(&mut restored, &obj_path).expect("reimport colored obj+mtl");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(ids.len(), 1);
        let ent = &restored.entities[&ids[0]];
        let rmesh = &restored.meshes[&ent.mesh_id.unwrap()].mesh;
        assert!(rmesh.vertices.iter().any(|v| v.position[1] > 0.0 && v.color[1] > 0.85 && v.color[0] < 0.2));
        assert!(rmesh.vertices.iter().any(|v| v.position[1] < 0.0 && v.color[0] > 0.88 && v.color[1] < 0.28));
        let rmat = &restored.materials[&ent.material_id.unwrap()];
        assert!((rmat.subsurface - 0.84).abs() < 1e-3);
        assert!((rmat.subsurface_color[1] - 0.88).abs() < 1e-3);
        assert!((rmat.subsurface_radius[0] - 0.35).abs() < 1e-3);
    }
}
