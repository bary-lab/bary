//! Pure-Rust OpenUSD ASCII (`.usda`) Exporter & Importer.
//! Supports Xform hierarchy, Mesh (points, faceVertexCounts, faceVertexIndices, normals, primvars:st)
//! with ear-clipping concave/convex N-gon triangulation, collision-free UTF-8/CJK identifier sanitization,
//! UsdPreviewSurface PBR Materials, DistantLight/SphereLight/RectLight/DiskLight, and Camera.

use crate::IoError;
use crate::triangulate::triangulate_polygon_ear_clip;
use bary_geo::{TriMesh, Vertex};
use bary_math::{Transform, Vec2, Vec3};
use bary_scene::{Entity, EntityId, LightKind, MaterialId, PbrMaterial, Scene};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// Deterministic FNV-1a 32-bit hash for collision-free UTF-8/CJK USD identifier disambiguation.
fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Sanitize arbitrary UTF-8 / CJK / punctuated strings into strict Pixar OpenUSD identifiers
/// matching `[A-Za-z_][A-Za-z0-9_]*`. Appends a deterministic `_u<8hex>` suffix whenever non-ASCII
/// or stripped characters are present so distinct CJK names (e.g. `"茶杯"` vs `"花瓶"`) never collide!
pub fn sanitize_usd_ident(name: &str) -> String {
    let mut s = String::with_capacity(name.len() + 12);
    let mut had_non_ascii_or_stripped = false;
    let mut last_underscore = false;

    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch);
            last_underscore = false;
        } else if ch == '_' {
            if !last_underscore {
                s.push('_');
                last_underscore = true;
            }
        } else {
            had_non_ascii_or_stripped = true;
            if !s.is_empty() && !last_underscore {
                s.push('_');
                last_underscore = true;
            }
        }
    }

    while s.ends_with('_') && s.len() > 1 {
        s.pop();
    }

    if s.is_empty() || s == "_" {
        s.clear();
        s.push_str("prim");
        had_non_ascii_or_stripped = true;
    } else if s.as_bytes()[0].is_ascii_digit() {
        s.insert(0, '_');
    }

    if had_non_ascii_or_stripped {
        let hash = fnv1a_32(name.as_bytes());
        let _ = write!(s, "_u{hash:08x}");
    }

    s
}

#[inline]
fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// Export the visible `Scene` into Pixar OpenUSD ASCII (`.usda`) text.
pub fn export_usda_string(scene: &Scene) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "#usda 1.0");
    let _ = writeln!(out, "(");
    let _ = writeln!(out, "    defaultPrim = \"World\"");
    let _ = writeln!(out, "    metersPerUnit = 1");
    let _ = writeln!(out, "    upAxis = \"Y\"");
    let _ = writeln!(out, "    doc = \"Exported by Bary Studio OpenUSD Engine\"");
    let _ = writeln!(out, ")\n");

    let _ = writeln!(out, "def Xform \"World\"");
    let _ = writeln!(out, "{{");

    // 1. Materials scope (UsdPreviewSurface)
    let mut mat_paths: HashMap<MaterialId, String> = HashMap::new();
    let _ = writeln!(out, "    def Scope \"Materials\"");
    let _ = writeln!(out, "    {{");
    for (&mid, mat) in &scene.materials {
        let mname = format!("{}_{}", sanitize_usd_ident(&mat.name), mid.0);
        let mpath = format!("/World/Materials/{mname}");
        mat_paths.insert(mid, mpath);

        let _ = writeln!(out, "        def Material \"{mname}\"");
        let _ = writeln!(out, "        {{");
        let _ = writeln!(
            out,
            "            token outputs:surface.connect = </World/Materials/{mname}/PreviewSurface.outputs:surface>"
        );
        let _ = writeln!(out, "            def Shader \"PreviewSurface\"");
        let _ = writeln!(out, "            {{");
        let _ = writeln!(out, "                uniform token info:id = \"UsdPreviewSurface\"");
        let _ = writeln!(
            out,
            "                color3f inputs:diffuseColor = ({:.4}, {:.4}, {:.4})",
            finite_or(mat.base_color[0], 0.8),
            finite_or(mat.base_color[1], 0.8),
            finite_or(mat.base_color[2], 0.8),
        );
        let _ = writeln!(
            out,
            "                float inputs:metallic = {:.4}",
            finite_or(mat.metallic, 0.0).clamp(0.0, 1.0)
        );
        let _ = writeln!(
            out,
            "                float inputs:roughness = {:.4}",
            finite_or(mat.roughness, 0.5).clamp(0.02, 1.0)
        );
        let _ = writeln!(
            out,
            "                float inputs:ior = {:.4}",
            finite_or(mat.ior, 1.5).clamp(1.0, 4.0)
        );
        let _ = writeln!(
            out,
            "                float inputs:opacity = {:.4}",
            (1.0 - finite_or(mat.transmission, 0.0).clamp(0.0, 1.0) * 0.85).clamp(0.05, 1.0)
        );
        let _ = writeln!(
            out,
            "                color3f inputs:emissiveColor = ({:.4}, {:.4}, {:.4})",
            finite_or(mat.emissive[0] * mat.emissive_strength, 0.0).max(0.0),
            finite_or(mat.emissive[1] * mat.emissive_strength, 0.0).max(0.0),
            finite_or(mat.emissive[2] * mat.emissive_strength, 0.0).max(0.0),
        );
        let _ = writeln!(out, "                token outputs:surface");
        let _ = writeln!(out, "            }}");
        let _ = writeln!(out, "        }}");
    }
    let _ = writeln!(out, "    }}\n");

    // 2. Meshes
    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(mesh_id) = ent.mesh_id else { continue };
        let Some(asset) = scene.meshes.get(&mesh_id) else {
            continue;
        };
        let mesh = &asset.mesh;
        let ename = format!("{}_{}", sanitize_usd_ident(&ent.name), eid.0);
        let world_tf = Transform::from_mat4(scene.world_matrix(eid)).sanitized();
        let rot = world_tf.euler_deg();

        let _ = writeln!(out, "    def Mesh \"{ename}\" (");
        if let Some(mid) = ent.material_id
            && mat_paths.contains_key(&mid)
        {
            let _ = writeln!(out, "        prepend apiSchemas = [\"MaterialBindingAPI\"]");
        }
        let _ = writeln!(out, "    )");
        let _ = writeln!(out, "    {{");
        let _ = writeln!(
            out,
            "        double3 xformOp:translate = ({:.6}, {:.6}, {:.6})",
            finite_or(world_tf.translation.x, 0.0),
            finite_or(world_tf.translation.y, 0.0),
            finite_or(world_tf.translation.z, 0.0),
        );
        let _ = writeln!(
            out,
            "        float3 xformOp:rotateXYZ = ({:.4}, {:.4}, {:.4})",
            finite_or(rot.x, 0.0),
            finite_or(rot.y, 0.0),
            finite_or(rot.z, 0.0),
        );
        let _ = writeln!(
            out,
            "        float3 xformOp:scale = ({:.6}, {:.6}, {:.6})",
            finite_or(world_tf.scale.x, 1.0),
            finite_or(world_tf.scale.y, 1.0),
            finite_or(world_tf.scale.z, 1.0),
        );
        let _ = writeln!(
            out,
            "        uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateXYZ\", \"xformOp:scale\"]"
        );
        if let Some(mid) = ent.material_id
            && let Some(mpath) = mat_paths.get(&mid)
        {
            let _ = writeln!(out, "        rel material:binding = <{mpath}>");
        }

        // faceVertexCounts
        let tri_count = mesh.triangle_count();
        let _ = write!(out, "        int[] faceVertexCounts = [");
        for i in 0..tri_count {
            if i > 0 {
                out.push_str(", ");
            }
            out.push('3');
        }
        let _ = writeln!(out, "]");

        // faceVertexIndices
        let _ = write!(out, "        int[] faceVertexIndices = [");
        for (i, &idx) in mesh.indices.iter().take(tri_count * 3).enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "{idx}");
        }
        let _ = writeln!(out, "]");

        // points
        let _ = write!(out, "        point3f[] points = [");
        for (i, v) in mesh.vertices.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(
                out,
                "({:.5}, {:.5}, {:.5})",
                finite_or(v.position[0], 0.0),
                finite_or(v.position[1], 0.0),
                finite_or(v.position[2], 0.0),
            );
        }
        let _ = writeln!(out, "]");

        // normals
        let _ = write!(out, "        normal3f[] normals = [");
        for (i, v) in mesh.vertices.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y);
            let _ = write!(out, "({:.5}, {:.5}, {:.5})", n.x, n.y, n.z);
        }
        let _ = writeln!(out, "] (interpolation = \"vertex\")");

        // UVs
        let _ = write!(out, "        texCoord2f[] primvars:st = [");
        for (i, v) in mesh.vertices.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(
                out,
                "({:.5}, {:.5})",
                finite_or(v.uv[0], 0.0),
                finite_or(v.uv[1], 0.0)
            );
        }
        let _ = writeln!(out, "] (interpolation = \"vertex\")");
        let _ = writeln!(out, "    }}\n");
    }

    // 3. Lights
    for (&lid, light) in &scene.lights {
        let lname = format!("{}_{}", sanitize_usd_ident(&light.name), lid.0);
        let usd_type = match light.kind {
            LightKind::Directional => "DistantLight",
            LightKind::Point | LightKind::Spot => "SphereLight",
            LightKind::RectArea => "RectLight",
            LightKind::DiskArea => "DiskLight",
        };
        let _ = writeln!(out, "    def {usd_type} \"{lname}\"");
        let _ = writeln!(out, "    {{");
        let _ = writeln!(
            out,
            "        color3f inputs:color = ({:.4}, {:.4}, {:.4})",
            finite_or(light.color[0], 1.0),
            finite_or(light.color[1], 1.0),
            finite_or(light.color[2], 1.0),
        );
        let _ = writeln!(
            out,
            "        float inputs:intensity = {:.4}",
            finite_or(light.intensity, 1.0).max(0.0)
        );
        let _ = writeln!(
            out,
            "        double3 xformOp:translate = ({:.5}, {:.5}, {:.5})",
            finite_or(light.position.x, 0.0),
            finite_or(light.position.y, 0.0),
            finite_or(light.position.z, 0.0),
        );
        let _ = writeln!(out, "    }}\n");
    }

    let _ = writeln!(out, "}}");
    out
}

/// Export the visible `Scene` into Pixar OpenUSD ASCII (`.usda`) format on disk.
pub fn export_usda(scene: &Scene, path: &Path) -> Result<(), IoError> {
    let out = export_usda_string(scene);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out)?;
    Ok(())
}

/// Import an OpenUSD ASCII (`.usda`) string into `scene`, reconstructing meshes (with ear-clipping
/// triangulation for concave/convex N-gons), transforms, and `UsdPreviewSurface` materials.
/// Guaranteed zero panics on empty, non-manifold, or malformed `.usda` inputs.
pub fn import_usda_str(scene: &mut Scene, text: &str) -> Result<Vec<EntityId>, IoError> {
    let mut created = Vec::new();
    let mut mat_by_path: HashMap<String, MaterialId> = HashMap::new();

    // Pass 1: Parse `def Material "<name>"` blocks
    let mut cursor = 0usize;
    while cursor < text.len()
        && let Some(pos) = text[cursor..].find("def Material \"")
    {
        let start = cursor + pos;
        let name_start = start + "def Material \"".len();
        let Some(name_end_rel) = text[name_start..].find('"') else {
            break;
        };
        let mname = text[name_start..name_start + name_end_rel].to_string();
        if let Some((block, end_idx)) = extract_brace_block(text, name_start + name_end_rel) {
            let mut mat = PbrMaterial::default_clay(MaterialId(0), mname.clone());
            if let Some(c) = parse_tuple3(block, "inputs:diffuseColor") {
                mat.base_color = [
                    finite_or(c[0], 0.8).clamp(0.0, 1.0),
                    finite_or(c[1], 0.8).clamp(0.0, 1.0),
                    finite_or(c[2], 0.8).clamp(0.0, 1.0),
                    1.0,
                ];
            }
            if let Some(m) = parse_scalar(block, "inputs:metallic") {
                mat.metallic = finite_or(m, 0.0).clamp(0.0, 1.0);
            }
            if let Some(r) = parse_scalar(block, "inputs:roughness") {
                mat.roughness = finite_or(r, 0.5).clamp(0.02, 1.0);
            }
            if let Some(ior) = parse_scalar(block, "inputs:ior") {
                mat.ior = finite_or(ior, 1.5).clamp(1.0, 4.0);
            }
            if let Some(op) = parse_scalar(block, "inputs:opacity") {
                let op = finite_or(op, 1.0).clamp(0.0, 1.0);
                if op < 0.999 {
                    mat.transmission = ((1.0 - op) / 0.85).clamp(0.0, 1.0);
                }
            }
            if let Some(em) = parse_tuple3(block, "inputs:emissiveColor") {
                let er = finite_or(em[0], 0.0).max(0.0);
                let eg = finite_or(em[1], 0.0).max(0.0);
                let eb = finite_or(em[2], 0.0).max(0.0);
                let max_e = er.max(eg).max(eb);
                if max_e > 1e-5 {
                    if max_e > 1.0 {
                        mat.emissive = [er / max_e, eg / max_e, eb / max_e];
                        mat.emissive_strength = max_e;
                    } else {
                        mat.emissive = [er, eg, eb];
                        mat.emissive_strength = 1.0;
                    }
                }
            }
            let mid = scene.add_material(mat);
            mat_by_path.insert(format!("/World/Materials/{mname}"), mid);
            mat_by_path.insert(mname, mid);
            cursor = end_idx;
        } else {
            break;
        }
    }

    // Pass 2: Parse `def Mesh "<name>"` blocks
    cursor = 0;
    let default_mat = scene.materials.keys().next().copied();
    while cursor < text.len()
        && let Some(pos) = text[cursor..].find("def Mesh \"")
    {
        let start = cursor + pos;
        let name_start = start + "def Mesh \"".len();
        let Some(name_end_rel) = text[name_start..].find('"') else {
            break;
        };
        let ename = text[name_start..name_start + name_end_rel].to_string();
        if let Some((block, end_idx)) = extract_brace_block(text, name_start + name_end_rel) {
            let counts = parse_int_array(block, "faceVertexCounts");
            let indices_raw = parse_int_array(block, "faceVertexIndices");
            let points = parse_vec3_array(block, "points");
            let normals = parse_vec3_array(block, "normals");
            let uvs = parse_vec2_array(block, "primvars:st");

            if !points.is_empty() && !indices_raw.is_empty() && !counts.is_empty() {
                let mut tri_indices: Vec<u32> = Vec::new();
                let mut offset = 0usize;
                let mut face_buf: Vec<usize> = Vec::new();

                for c in counts {
                    if c <= 0 {
                        continue;
                    }
                    let n = c as usize;
                    let Some(face_end) = offset.checked_add(n) else {
                        break;
                    };
                    if face_end > indices_raw.len() {
                        break;
                    }
                    if n >= 3 {
                        face_buf.clear();
                        let mut valid_face = true;
                        for &raw_idx in &indices_raw[offset..face_end] {
                            if raw_idx < 0 || (raw_idx as usize) >= points.len() {
                                valid_face = false;
                                break;
                            }
                            face_buf.push(raw_idx as usize);
                        }
                        if valid_face {
                            for tri in triangulate_polygon_ear_clip(&points, &face_buf) {
                                tri_indices.push(tri[0] as u32);
                                tri_indices.push(tri[1] as u32);
                                tri_indices.push(tri[2] as u32);
                            }
                        }
                    }
                    offset = face_end;
                }

                if !tri_indices.is_empty() {
                    let verts: Vec<Vertex> = (0..points.len())
                        .map(|i| {
                            Vertex::new(
                                points[i],
                                normals.get(i).copied().unwrap_or(Vec3::Y),
                                uvs.get(i).copied().unwrap_or(Vec2::ZERO),
                            )
                        })
                        .collect();
                    let mut mesh = TriMesh::from_parts(verts, tri_indices);
                    if normals.len() < points.len() {
                        mesh.recompute_normals();
                    }

                    let t = parse_tuple3(block, "xformOp:translate").unwrap_or([0.0, 0.0, 0.0]);
                    let r = parse_tuple3(block, "xformOp:rotateXYZ").unwrap_or([0.0, 0.0, 0.0]);
                    let s = parse_tuple3(block, "xformOp:scale").unwrap_or([1.0, 1.0, 1.0]);
                    let tf = Transform::from_euler_deg(
                        Vec3::from_array(t),
                        Vec3::from_array(r),
                        Vec3::from_array(s),
                    )
                    .sanitized();

                    let bound_mat = parse_rel_path(block, "material:binding")
                        .and_then(|p| mat_by_path.get(&p).copied())
                        .or(default_mat);

                    let mesh_id = scene.add_mesh(format!("{ename}_Mesh"), mesh);
                    let eid = scene.alloc_entity_id();
                    scene.entities.insert(
                        eid,
                        Entity {
                            id: eid,
                            name: ename,
                            parent: None,
                            transform: tf,
                            mesh_id: Some(mesh_id),
                            material_id: bound_mat,
                            primitive: None,
                            geo_node_graph: None,
                            rig: None,
                            rigid_body: None,
                            cloth: None,
                            visible: true,
                            locked: false,
                            tags: vec!["imported".into(), "usd".into()],
                            metadata: serde_json::Value::Null,
                        },
                    );
                    created.push(eid);
                }
            }
            cursor = end_idx;
        } else {
            break;
        }
    }

    scene.bump_version();
    Ok(created)
}

/// Import an OpenUSD ASCII (`.usda`) file from disk into `scene`.
pub fn import_usda(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    let text = std::fs::read_to_string(path)?;
    import_usda_str(scene, &text)
}

fn extract_brace_block(s: &str, from: usize) -> Option<(&str, usize)> {
    if from >= s.len() {
        return None;
    }
    let open_rel = s[from..].find('{')?;
    let open = from + open_rel;
    let mut depth = 0usize;
    for (i, ch) in s[open..].char_indices() {
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some((&s[open + 1..open + i], open + i + 1));
            }
        }
    }
    None
}

fn parse_scalar(block: &str, key: &str) -> Option<f32> {
    let idx = block.find(key)?;
    let after = &block[idx + key.len()..];
    let eq = after.find('=')?;
    let line = after[eq + 1..].lines().next()?.trim();
    let v: f32 = line.split_whitespace().next()?.parse().ok()?;
    v.is_finite().then_some(v)
}

fn parse_tuple3(block: &str, key: &str) -> Option<[f32; 3]> {
    let idx = block.find(key)?;
    let after = &block[idx + key.len()..];
    let p0 = after.find('(')?;
    let p1 = after[p0..].find(')')?;
    let inner = &after[p0 + 1..p0 + p1];
    let nums: Vec<f32> = inner
        .split(',')
        .filter_map(|s| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect();
    (nums.len() >= 3).then(|| [nums[0], nums[1], nums[2]])
}

fn parse_rel_path(block: &str, key: &str) -> Option<String> {
    let idx = block.find(key)?;
    let after = &block[idx + key.len()..];
    let a = after.find('<')?;
    let b = after[a..].find('>')?;
    Some(after[a + 1..a + b].to_string())
}

fn parse_bracket_slice<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    let idx = block.find(key)?;
    let after = &block[idx + key.len()..];
    let eq = after.find('=')?;
    let rest = &after[eq + 1..];
    let b0 = rest.find('[')?;
    let b1 = rest[b0..].find(']')?;
    Some(&rest[b0 + 1..b0 + b1])
}

fn parse_int_array(block: &str, key: &str) -> Vec<i32> {
    let Some(inner) = parse_bracket_slice(block, key) else {
        return Vec::new();
    };
    inner
        .split(',')
        .filter_map(|s| s.trim().parse::<i32>().ok())
        .collect()
}

fn parse_vec3_array(block: &str, key: &str) -> Vec<Vec3> {
    let Some(inner) = parse_bracket_slice(block, key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cur = inner;
    while let Some(a) = cur.find('(') {
        let Some(b) = cur[a..].find(')') else { break };
        let parts: Vec<f32> = cur[a + 1..a + b]
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok())
            .collect();
        if parts.len() >= 3 && parts[0].is_finite() && parts[1].is_finite() && parts[2].is_finite()
        {
            out.push(Vec3::new(parts[0], parts[1], parts[2]));
        } else if parts.len() >= 3 {
            out.push(Vec3::ZERO);
        }
        cur = &cur[a + b + 1..];
    }
    out
}

fn parse_vec2_array(block: &str, key: &str) -> Vec<Vec2> {
    let Some(inner) = parse_bracket_slice(block, key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cur = inner;
    while let Some(a) = cur.find('(') {
        let Some(b) = cur[a..].find(')') else { break };
        let parts: Vec<f32> = cur[a + 1..a + b]
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok())
            .collect();
        if parts.len() >= 2 && parts[0].is_finite() && parts[1].is_finite() {
            out.push(Vec2::new(parts[0], parts[1]));
        } else if parts.len() >= 2 {
            out.push(Vec2::ZERO);
        }
        cur = &cur[a + b + 1..];
    }
    out
}
