//! Pure-Rust OpenUSD ASCII (`.usda`) Exporter & Importer.
//! Supports Xform hierarchy, Mesh (points, faceVertexCounts, faceVertexIndices, normals, primvars:st)
//! with ear-clipping concave/convex N-gon triangulation, collision-free UTF-8/CJK identifier sanitization,
//! UsdPreviewSurface PBR Materials, DistantLight/SphereLight/RectLight/DiskLight, and Camera.

use crate::IoError;
use crate::triangulate::triangulate_polygon_ear_clip;
use bary_geo::{TriMesh, Vertex};
use bary_math::{Mat3, Quat, Transform, Vec2, Vec3};
use bary_scene::{
    AlphaMode, Entity, EntityId, InterpolationMode, Keyframe, Light, LightKind, MaterialId, MeshId,
    PbrMaterial, Scene, TextureData, TextureId, TrackTarget,
};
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

fn usd_tex_rel_path(tid: TextureId, tex: &TextureData) -> String {
    format!("textures/tex_{}_{}.png", tid.0, sanitize_usd_ident(&tex.name))
}

/// Build an orthonormal orientation quaternion whose local `-Z` points along `dir`
/// and local `+Y` aligns as closely as possible with `up_hint` (matching OpenUSD Camera & UsdLux).
fn look_dir_quat(dir: Vec3, up_hint: Vec3) -> Quat {
    let fwd = dir.normalize_or(Vec3::NEG_Z);
    let mut up = up_hint.normalize_or(Vec3::Y);
    if fwd.dot(up).abs() > 0.999 {
        up = if fwd.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
    }
    let right = fwd.cross(up).normalize_or(Vec3::X);
    let true_up = right.cross(fwd).normalize_or(Vec3::Y);
    Quat::from_mat3(&Mat3::from_cols(right, true_up, -fwd)).normalize()
}

fn push_mat_binding(
    out: &mut String,
    indent: &str,
    mat_id: Option<MaterialId>,
    mat_paths: &[(MaterialId, String)],
    scene: &Scene,
) {
    if let Some(mid) = mat_id
        && let Ok(idx) = mat_paths.binary_search_by_key(&mid, |&(k, _)| k)
    {
        let mpath = &mat_paths[idx].1;
        let _ = writeln!(out, "{indent}rel material:binding = <{mpath}>");
        if scene.materials.get(&mid).is_some_and(|m| m.double_sided) {
            let _ = writeln!(out, "{indent}uniform bool doubleSided = 1");
        }
    }
}

fn parse_xform_op(block: &str, default_t: [f32; 3]) -> Transform {
    let t = parse_tuple3(block, "xformOp:translate").unwrap_or(default_t);
    let r = parse_tuple3(block, "xformOp:rotateXYZ").unwrap_or([0.0, 0.0, 0.0]);
    let s = parse_tuple3(block, "xformOp:scale").unwrap_or([1.0, 1.0, 1.0]);
    Transform::from_euler_deg(Vec3::from_array(t), Vec3::from_array(r), Vec3::from_array(s))
        .sanitized()
}

fn push_tuple_f32(out: &mut String, first: bool, vals: &[f32]) {
    if !first {
        out.push_str(", ");
    }
    out.push('(');
    for (j, &c) in vals.iter().enumerate() {
        if j > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{:.5}", finite_or(c, 0.0));
    }
    out.push(')');
}

fn write_usd_mesh_geom(out: &mut String, indent: &str, mesh: &TriMesh) {
    let tri_count = mesh.triangle_count();
    let _ = write!(out, "{indent}int[] faceVertexCounts = [");
    for i in 0..tri_count {
        if i > 0 {
            out.push_str(", ");
        }
        out.push('3');
    }
    let _ = write!(out, "]\n{indent}int[] faceVertexIndices = [");
    for (i, &idx) in mesh.indices.iter().take(tri_count * 3).enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{idx}");
    }
    let _ = write!(out, "]\n{indent}point3f[] points = [");
    for (i, v) in mesh.vertices.iter().enumerate() {
        push_tuple_f32(out, i == 0, &v.position);
    }
    let _ = write!(out, "]\n{indent}normal3f[] normals = [");
    for (i, v) in mesh.vertices.iter().enumerate() {
        let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array();
        push_tuple_f32(out, i == 0, &n);
    }
    let _ = write!(
        out,
        "] (interpolation = \"vertex\")\n{indent}texCoord2f[] primvars:st = ["
    );
    for (i, v) in mesh.vertices.iter().enumerate() {
        push_tuple_f32(out, i == 0, &v.uv);
    }
    out.push_str("] (interpolation = \"vertex\")\n");

    let has_rgb = mesh.vertices.iter().any(|v| {
        (v.color[0] - 1.0).abs() > 1e-4
            || (v.color[1] - 1.0).abs() > 1e-4
            || (v.color[2] - 1.0).abs() > 1e-4
    });
    let has_alpha = mesh.vertices.iter().any(|v| (v.color[3] - 1.0).abs() > 1e-4);
    if has_rgb {
        let _ = write!(out, "{indent}color3f[] primvars:displayColor = [");
        for (i, v) in mesh.vertices.iter().enumerate() {
            let c = [
                finite_or(v.color[0], 1.0).clamp(0.0, 1.0),
                finite_or(v.color[1], 1.0).clamp(0.0, 1.0),
                finite_or(v.color[2], 1.0).clamp(0.0, 1.0),
            ];
            push_tuple_f32(out, i == 0, &c);
        }
        out.push_str("] (interpolation = \"vertex\")\n");
    }
    if has_alpha {
        let _ = write!(out, "{indent}float[] primvars:displayOpacity = [");
        for (i, v) in mesh.vertices.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "{:.5}", finite_or(v.color[3], 1.0).clamp(0.0, 1.0));
        }
        out.push_str("] (interpolation = \"vertex\")\n");
    }
}

#[inline(never)]
fn usd_f(out: &mut String, prefix: &str, v: f32) {
    let _ = writeln!(out, "{prefix}{:.4}", finite_or(v, 0.0));
}

#[inline(never)]
fn usd_v3(out: &mut String, prefix: &str, v: [f32; 3]) {
    let _ = writeln!(
        out,
        "{prefix}({:.4}, {:.4}, {:.4})",
        finite_or(v[0], 0.0),
        finite_or(v[1], 0.0),
        finite_or(v[2], 0.0),
    );
}

#[inline(never)]
fn usd_xform(out: &mut String, pos: Vec3, rot: Vec3, scale: Option<Vec3>) {
    let _ = writeln!(
        out,
        "        double3 xformOp:translate = ({:.5}, {:.5}, {:.5})\n        float3 xformOp:rotateXYZ = ({:.4}, {:.4}, {:.4})",
        finite_or(pos.x, 0.0),
        finite_or(pos.y, 0.0),
        finite_or(pos.z, 0.0),
        finite_or(rot.x, 0.0),
        finite_or(rot.y, 0.0),
        finite_or(rot.z, 0.0),
    );
    if let Some(s) = scale {
        let _ = writeln!(
            out,
            "        float3 xformOp:scale = ({:.5}, {:.5}, {:.5})",
            finite_or(s.x, 1.0),
            finite_or(s.y, 1.0),
            finite_or(s.z, 1.0),
        );
    }
}

/// Export the visible `Scene` into Pixar OpenUSD ASCII (`.usda`) text,
/// including `timeSamples` keyframe animation curves when `scene.animation.tracks` is populated.
pub fn export_usda_string(scene: &Scene) -> String {
    let mut out = String::new();
    let fps = finite_or(scene.animation.fps, 30.0).clamp(1.0, 240.0);
    let has_anim = scene.animation.tracks.iter().any(|t| !t.keyframes.is_empty());
    let max_t = scene
        .animation
        .tracks
        .iter()
        .flat_map(|t| t.keyframes.iter().map(|k| finite_or(k.time, 0.0)))
        .fold(finite_or(scene.animation.duration, 0.0), f32::max)
        .max(0.0);
    let end_tc = (max_t * fps).round().max(0.0);

    out.push_str("#usda 1.0\n(\n    defaultPrim = \"World\"\n    metersPerUnit = 1\n    upAxis = \"Y\"\n");
    if has_anim {
        out.push_str("    startTimeCode = 0\n");
        usd_f(&mut out, "    endTimeCode = ", end_tc);
        usd_f(&mut out, "    framesPerSecond = ", fps);
        usd_f(&mut out, "    timeCodesPerSecond = ", fps);
    }
    out.push_str(
        "    doc = \"Exported by Bary Studio OpenUSD Engine\"\n)\n\ndef Xform \"World\"\n{\n    def Scope \"Materials\"\n    {\n",
    );

    // 1. Materials scope (UsdPreviewSurface; `scene.materials` is already sorted by MaterialId -> zero HashMap bloat)
    let mut mat_paths: Vec<(MaterialId, String)> = Vec::with_capacity(scene.materials.len());
    for (&mid, mat) in &scene.materials {
        let mname = format!("{}_{}", sanitize_usd_ident(&mat.name), mid.0);
        let mpath = format!("/World/Materials/{mname}");
        mat_paths.push((mid, mpath));

        let _ = writeln!(
            out,
            "        def Material \"{mname}\"\n        {{\n            token outputs:surface.connect = </World/Materials/{mname}/PreviewSurface.outputs:surface>\n            def Shader \"PreviewSurface\"\n            {{\n                uniform token info:id = \"UsdPreviewSurface\""
        );
        usd_v3(
            &mut out,
            "                color3f inputs:diffuseColor = ",
            [
                finite_or(mat.base_color[0], 0.8),
                finite_or(mat.base_color[1], 0.8),
                finite_or(mat.base_color[2], 0.8),
            ],
        );
        usd_f(&mut out, "                float inputs:metallic = ", finite_or(mat.metallic, 0.0).clamp(0.0, 1.0));
        usd_f(&mut out, "                float inputs:roughness = ", finite_or(mat.roughness, 0.5).clamp(0.02, 1.0));
        usd_f(&mut out, "                float inputs:ior = ", finite_or(mat.ior, 1.5).clamp(1.0, 4.0));
        let opacity = if mat.transmission > 1e-4 {
            (1.0 - finite_or(mat.transmission, 0.0).clamp(0.0, 1.0) * 0.85).clamp(0.05, 1.0)
        } else {
            finite_or(mat.base_color[3], 1.0).clamp(0.0, 1.0)
        };
        usd_f(&mut out, "                float inputs:opacity = ", opacity);
        if mat.alpha_mode == AlphaMode::Mask {
            usd_f(&mut out, "                float inputs:opacityThreshold = ", finite_or(mat.alpha_cutoff, 0.5).clamp(0.001, 1.0));
        } else if mat.alpha_mode == AlphaMode::Blend && mat.transmission <= 1e-4 {
            out.push_str("                custom token bary:alphaMode = \"blend\"\n");
        }
        if mat.transmission > 1e-4 {
            usd_f(&mut out, "                custom float bary:transmission = ", finite_or(mat.transmission, 0.0).clamp(0.0, 1.0));
        }
        if mat.unlit {
            out.push_str("                custom float bary:unlit = 1.0000\n");
        }
        if mat.subsurface > 1e-4 {
            usd_f(&mut out, "                custom float bary:subsurface = ", finite_or(mat.subsurface, 0.0).clamp(0.0, 1.0));
            usd_v3(&mut out, "                custom color3f bary:subsurfaceColor = ", mat.subsurface_color);
            usd_v3(&mut out, "                custom float3 bary:subsurfaceRadius = ", mat.subsurface_radius);
        }
        if mat.clearcoat > 1e-4 {
            usd_f(&mut out, "                float inputs:clearcoat = ", finite_or(mat.clearcoat, 0.0).clamp(0.0, 1.0));
            usd_f(&mut out, "                float inputs:clearcoatRoughness = ", finite_or(mat.clearcoat_roughness, 0.1).clamp(0.01, 1.0));
        }
        usd_v3(
            &mut out,
            "                color3f inputs:emissiveColor = ",
            [
                finite_or(mat.emissive[0] * mat.emissive_strength, 0.0).max(0.0),
                finite_or(mat.emissive[1] * mat.emissive_strength, 0.0).max(0.0),
                finite_or(mat.emissive[2] * mat.emissive_strength, 0.0).max(0.0),
            ],
        );
        let alb_tex = mat.albedo_texture.and_then(|id| scene.textures.get(&id).map(|t| (id, t)));
        let nrm_tex = mat.normal_texture.and_then(|id| scene.textures.get(&id).map(|t| (id, t)));
        let mr_tex = mat.metallic_roughness_texture.and_then(|id| scene.textures.get(&id).map(|t| (id, t)));
        let em_tex = mat.emissive_texture.and_then(|id| scene.textures.get(&id).map(|t| (id, t)));
        let wire_alpha_tex = alb_tex.is_some() && mat.alpha_mode != AlphaMode::Opaque;
        for (present, decl, dst) in [
            (alb_tex.is_some(), "color3f inputs:diffuseColor", "DiffuseTex.outputs:rgb"),
            (wire_alpha_tex, "float inputs:opacity", "DiffuseTex.outputs:a"),
            (nrm_tex.is_some(), "normal3f inputs:normal", "NormalTex.outputs:rgb"),
            (mr_tex.is_some(), "float inputs:roughness", "MetalRoughTex.outputs:g"),
            (mr_tex.is_some(), "float inputs:metallic", "MetalRoughTex.outputs:b"),
            (em_tex.is_some(), "color3f inputs:emissiveColor", "EmissiveTex.outputs:rgb"),
        ] {
            if present {
                let _ = writeln!(out, "                {decl}.connect = </World/Materials/{mname}/{dst}>");
            }
        }
        out.push_str("                token outputs:surface\n            }\n");
        if alb_tex.is_some() || nrm_tex.is_some() || mr_tex.is_some() || em_tex.is_some() {
            out.push_str("            def Shader \"PrimvarSt\"\n            {\n                uniform token info:id = \"UsdPrimvarReader_float2\"\n                string inputs:varname = \"st\"\n                float2 outputs:result\n            }\n");
            for (sname, slot, cs, is_nrm, is_mr, emit_alpha) in [
                ("DiffuseTex", alb_tex, "sRGB", false, false, wire_alpha_tex),
                ("NormalTex", nrm_tex, "raw", true, false, false),
                ("MetalRoughTex", mr_tex, "raw", false, true, false),
                ("EmissiveTex", em_tex, "sRGB", false, false, false),
            ] {
                if let Some((tid, tex)) = slot {
                    let rel = usd_tex_rel_path(tid, tex);
                    let _ = writeln!(
                        out,
                        "            def Shader \"{sname}\"\n            {{\n                uniform token info:id = \"UsdUVTexture\"\n                asset inputs:file = @{rel}@\n                token inputs:sourceColorSpace = \"{cs}\"\n                float2 inputs:st.connect = </World/Materials/{mname}/PrimvarSt.outputs:result>"
                    );
                    if is_nrm {
                        out.push_str("                float4 inputs:scale = (2, 2, 2, 1)\n                float4 inputs:bias = (-1, -1, -1, 0)\n");
                    }
                    if is_mr {
                        out.push_str("                float outputs:g\n                float outputs:b\n            }\n");
                    } else if emit_alpha {
                        out.push_str("                float3 outputs:rgb\n                float outputs:a\n            }\n");
                    } else {
                        out.push_str("                float3 outputs:rgb\n            }\n");
                    }
                }
            }
        }
        out.push_str("        }\n");
    }
    out.push_str("    }\n\n");

    // 2. Meshes & UsdGeomPointInstancer deduplication for shared static `(mesh_id, material_id)` groups
    let is_entity_animated = |eid: EntityId| -> bool {
        scene.animation.tracks.iter().any(|t| {
            !t.keyframes.is_empty()
                && matches!(
                    t.target,
                    TrackTarget::EntityTranslation { entity_id }
                        | TrackTarget::EntityRotationEuler { entity_id }
                        | TrackTarget::EntityScale { entity_id }
                        if entity_id == eid
                )
        })
    };

    type InstGroup = ((MeshId, Option<MaterialId>), Vec<EntityId>);
    let mut inst_groups: Vec<InstGroup> = Vec::new();
    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) || is_entity_animated(eid) {
            continue;
        }
        let Some(mesh_id) = ent.mesh_id else { continue };
        if !scene.meshes.contains_key(&mesh_id) {
            continue;
        }
        let key = (mesh_id, ent.material_id);
        if let Some((_, list)) = inst_groups.iter_mut().find(|(k, _)| *k == key) {
            list.push(eid);
        } else {
            inst_groups.push((key, vec![eid]));
        }
    }
    let instanced_groups: Vec<InstGroup> = inst_groups
        .into_iter()
        .filter(|(_, list)| list.len() >= 2)
        .collect();

    if !instanced_groups.is_empty() {
        out.push_str("    def Scope \"Prototypes\"\n    {\n");
        for &((mesh_id, mat_id), _) in &instanced_groups {
            let Some(asset) = scene.meshes.get(&mesh_id) else {
                continue;
            };
            let mat_tag = mat_id.map(|m| m.0).unwrap_or(0);
            let pname = format!("Proto_{}_{}_m{}", sanitize_usd_ident(&asset.name), mesh_id.0, mat_tag);
            let _ = writeln!(out, "        def Mesh \"{pname}\" (");
            if let Some(mid) = mat_id
                && mat_paths.binary_search_by_key(&mid, |&(k, _)| k).is_ok()
            {
                out.push_str("            prepend apiSchemas = [\"MaterialBindingAPI\"]\n");
            }
            out.push_str("        )\n        {\n");
            push_mat_binding(&mut out, "            ", mat_id, &mat_paths, scene);
            write_usd_mesh_geom(&mut out, "            ", &asset.mesh);
            out.push_str("        }\n");
        }
        out.push_str("    }\n\n");

        for ((mesh_id, mat_id), eids) in &instanced_groups {
            let Some(asset) = scene.meshes.get(mesh_id) else {
                continue;
            };
            let mat_tag = mat_id.map(|m| m.0).unwrap_or(0);
            let base_id = sanitize_usd_ident(&asset.name);
            let pname = format!("Proto_{base_id}_{}_m{mat_tag}", mesh_id.0);
            let iname = format!("Instancer_{base_id}_{}_m{mat_tag}", mesh_id.0);
            let _ = writeln!(out, "    def PointInstancer \"{iname}\"");
            let _ = writeln!(out, "    {{");
            let _ = writeln!(out, "        rel prototypes = [</World/Prototypes/{pname}>]");
            out.push_str("        int[] protoIndices = [");
            for i in 0..eids.len() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push('0');
            }
            out.push_str("]\n        point3f[] positions = [");
            let tfs: Vec<Transform> = eids
                .iter()
                .map(|&eid| Transform::from_mat4(scene.world_matrix(eid)).sanitized())
                .collect();
            for (i, tf) in tfs.iter().enumerate() {
                push_tuple_f32(&mut out, i == 0, &tf.translation.to_array());
            }
            out.push_str("]\n        quath[] orientations = [");
            for (i, tf) in tfs.iter().enumerate() {
                let q = tf.rotation.normalize();
                push_tuple_f32(
                    &mut out,
                    i == 0,
                    &[
                        finite_or(q.w, 1.0),
                        finite_or(q.x, 0.0),
                        finite_or(q.y, 0.0),
                        finite_or(q.z, 0.0),
                    ],
                );
            }
            out.push_str("]\n        float3[] scales = [");
            for (i, tf) in tfs.iter().enumerate() {
                push_tuple_f32(
                    &mut out,
                    i == 0,
                    &[
                        finite_or(tf.scale.x, 1.0),
                        finite_or(tf.scale.y, 1.0),
                        finite_or(tf.scale.z, 1.0),
                    ],
                );
            }
            out.push_str("]\n    }\n\n");
        }
    }

    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(mesh_id) = ent.mesh_id else { continue };
        if !is_entity_animated(eid)
            && instanced_groups
                .iter()
                .any(|&(k, _)| k == (mesh_id, ent.material_id))
        {
            continue;
        }
        let Some(asset) = scene.meshes.get(&mesh_id) else {
            continue;
        };
        let mesh = &asset.mesh;
        let ename = format!("{}_{}", sanitize_usd_ident(&ent.name), eid.0);
        let world_tf = Transform::from_mat4(scene.world_matrix(eid)).sanitized();
        let rot = world_tf.euler_deg();

        let _ = writeln!(out, "    def Mesh \"{ename}\" (");
        if let Some(mid) = ent.material_id
            && mat_paths.binary_search_by_key(&mid, |&(k, _)| k).is_ok()
        {
            out.push_str("        prepend apiSchemas = [\"MaterialBindingAPI\"]\n");
        }
        out.push_str("    )\n    {\n");
        usd_xform(&mut out, world_tf.translation, rot, Some(world_tf.scale));
        // Optional Pixar OpenUSD `timeSamples` keyframe tracks for translation, rotation, and scale
        for (usd_attr, target) in [
            ("double3 xformOp:translate.timeSamples", TrackTarget::EntityTranslation { entity_id: eid }),
            ("float3 xformOp:rotateXYZ.timeSamples", TrackTarget::EntityRotationEuler { entity_id: eid }),
            ("float3 xformOp:scale.timeSamples", TrackTarget::EntityScale { entity_id: eid }),
        ] {
            if let Some(track) = scene
                .animation
                .tracks
                .iter()
                .find(|t| t.target == target && !t.keyframes.is_empty())
            {
                let _ = writeln!(out, "        {usd_attr} = {{");
                for kf in &track.keyframes {
                    let tc = finite_or(kf.time, 0.0).max(0.0) * fps;
                    let _ = writeln!(
                        out,
                        "            {:.4}: ({:.6}, {:.6}, {:.6}),",
                        tc,
                        finite_or(kf.value[0], 0.0),
                        finite_or(kf.value[1], 0.0),
                        finite_or(kf.value[2], 0.0),
                    );
                }
                out.push_str("        }\n");
            }
        }
        out.push_str(
            "        uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateXYZ\", \"xformOp:scale\"]\n",
        );
        push_mat_binding(&mut out, "        ", ent.material_id, &mat_paths, scene);

        write_usd_mesh_geom(&mut out, "        ", mesh);
        out.push_str("    }\n\n");
    }

    // 3. Lights (UsdLux with full aim rotation, area geometry & ShapingAPI spotlights/gridded softboxes)
    for (&lid, light) in &scene.lights {
        if !light.enabled {
            continue;
        }
        let lname = format!("{}_{}", sanitize_usd_ident(&light.name), lid.0);
        let usd_type = match light.kind {
            LightKind::Directional => "DistantLight",
            LightKind::Point | LightKind::Spot => "SphereLight",
            LightKind::RectArea => "RectLight",
            LightKind::DiskArea => "DiskLight",
        };
        let is_spot = light.kind == LightKind::Spot;
        let is_gridded_area =
            matches!(light.kind, LightKind::RectArea | LightKind::DiskArea) && light.spread_deg < 179.9;
        if is_spot || is_gridded_area {
            let _ = writeln!(
                out,
                "    def {usd_type} \"{lname}\" (\n        prepend apiSchemas = [\"ShapingAPI\"]\n    )"
            );
        } else {
            let _ = writeln!(out, "    def {usd_type} \"{lname}\"");
        }
        out.push_str("    {\n");
        usd_v3(
            &mut out,
            "        color3f inputs:color = ",
            [
                finite_or(light.color[0], 1.0),
                finite_or(light.color[1], 1.0),
                finite_or(light.color[2], 1.0),
            ],
        );
        usd_f(
            &mut out,
            "        float inputs:intensity = ",
            finite_or(light.effective_radiometric_intensity(), 1.0).max(0.0),
        );
        match light.kind {
            LightKind::RectArea => {
                usd_f(&mut out, "        float inputs:width = ", finite_or(light.size[0], 1.0).max(0.01));
                usd_f(&mut out, "        float inputs:height = ", finite_or(light.size[1], 1.0).max(0.01));
                if is_gridded_area {
                    usd_f(
                        &mut out,
                        "        float inputs:shaping:cone:angle = ",
                        finite_or(light.spread_deg, 180.0).clamp(5.0, 180.0) * 0.5,
                    );
                }
            }
            LightKind::DiskArea => {
                usd_f(&mut out, "        float inputs:radius = ", (finite_or(light.size[0], 1.0) * 0.5).max(0.01));
                if is_gridded_area {
                    usd_f(
                        &mut out,
                        "        float inputs:shaping:cone:angle = ",
                        finite_or(light.spread_deg, 180.0).clamp(5.0, 180.0) * 0.5,
                    );
                }
            }
            LightKind::Point | LightKind::Spot => {
                usd_f(&mut out, "        float inputs:radius = ", finite_or(light.size[0], 0.1).max(0.01));
                if is_spot {
                    let outer = finite_or(light.outer_cone_deg, 45.0).clamp(1.0, 89.0);
                    let inner = finite_or(light.inner_cone_deg, 25.0).clamp(0.0, outer);
                    let softness = (1.0 - inner / outer.max(1e-3)).clamp(0.0, 1.0);
                    usd_f(&mut out, "        float inputs:shaping:cone:angle = ", outer);
                    usd_f(&mut out, "        float inputs:shaping:cone:softness = ", softness);
                }
            }
            LightKind::Directional => {
                out.push_str("        float inputs:angle = 0.5300\n");
            }
        }
        let rot_q = look_dir_quat(light.direction, light.up);
        let rot = Transform {
            translation: light.position,
            rotation: rot_q,
            scale: Vec3::ONE,
        }
        .euler_deg();
        usd_xform(&mut out, light.position, rot, None);
        out.push_str("        uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateXYZ\"]\n    }\n\n");
    }

    // 3b. UsdLux DomeLight for equirectangular HDRI environment panoramas (Pixar OpenUSD / Blender / Solaris)
    if let Some(ref hdri_path) = scene.environment.hdri_path
        && !hdri_path.trim().is_empty()
    {
        let clean_path = hdri_path.trim().replace('@', "");
        let rot_y_deg = finite_or(scene.environment.background_rotation, 0.0).to_degrees();
        let _ = writeln!(
            out,
            "    def DomeLight \"EnvironmentDome\"\n    {{\n        asset inputs:texture:file = @{clean_path}@\n        token inputs:texture:format = \"latlong\"\n        float inputs:intensity = {:.4}\n        color3f inputs:color = (1.0000, 1.0000, 1.0000)",
            finite_or(scene.environment.ambient_intensity, 1.0).max(0.0),
        );
        if rot_y_deg.abs() > 1e-3 {
            let _ = writeln!(
                out,
                "        float xformOp:rotateY = {rot_y_deg:.4}\n        uniform token[] xformOpOrder = [\"xformOp:rotateY\"]"
            );
        }
        out.push_str("    }\n\n");
    }

    // 4. Active Camera (OpenUSD right-handed Y-up, local -Z forward, perspective or orthographic + aperture offset)
    if let Some(cam) = scene.cameras.get(&scene.active_camera) {
        let cname = sanitize_usd_ident(&cam.name);
        let fwd = (cam.target - cam.position).normalize_or(Vec3::NEG_Z);
        let rot_q = look_dir_quat(fwd, cam.up);
        let rot = Transform {
            translation: cam.position,
            rotation: rot_q,
            scale: Vec3::ONE,
        }
        .euler_deg();
        let is_ortho = cam.is_orthographic();
        let fov_rad = finite_or(cam.fov_y_deg, 45.0).clamp(5.0, 150.0).to_radians();
        // OpenUSD UsdGeomCamera apertures are expressed in tenths of scene units (0.1 m)
        let vert_ap = if is_ortho {
            (finite_or(cam.ortho_half_height, 5.0).max(1e-3)) * 20.0
        } else {
            24.0f32
        };
        let horiz_ap = vert_ap * 1.5;
        let focal_len = (24.0 * 0.5) / (fov_rad * 0.5).tan().max(1e-4);
        let near = finite_or(cam.near, 0.01).max(1e-4);
        let far = finite_or(cam.far, 500.0).max(near + 0.1);
        let _ = writeln!(
            out,
            "    def Camera \"{cname}\"\n    {{\n        token projection = \"{}\"",
            if is_ortho { "orthographic" } else { "perspective" },
        );
        usd_f(&mut out, "        float focalLength = ", focal_len);
        usd_f(&mut out, "        float horizontalAperture = ", horiz_ap);
        usd_f(&mut out, "        float verticalAperture = ", vert_ap);
        let sx = finite_or(cam.shift_x, 0.0).clamp(-2.0, 2.0);
        let sy = finite_or(cam.shift_y, 0.0).clamp(-2.0, 2.0);
        if sx.abs() > 1e-6 {
            usd_f(&mut out, "        float horizontalApertureOffset = ", sx * horiz_ap);
        }
        if sy.abs() > 1e-6 {
            usd_f(&mut out, "        float verticalApertureOffset = ", sy * vert_ap);
        }
        let _ = writeln!(out, "        float2 clippingRange = ({:.5}, {:.4})", near, far);
        let dof_ap = finite_or(cam.dof_aperture, 0.0).max(0.0);
        let dof_fd = finite_or(cam.dof_focus_distance, 0.0).max(0.0);
        if dof_ap > 1e-6 || dof_fd > 1e-3 {
            usd_f(&mut out, "        float focusDistance = ", cam.effective_focus_distance());
            if dof_ap > 1e-6 {
                usd_f(
                    &mut out,
                    "        float fStop = ",
                    bary_scene::Camera::aperture_radius_to_f_stop(dof_ap, focal_len),
                );
            }
        }
        usd_xform(&mut out, cam.position, rot, None);
        out.push_str("        uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateXYZ\"]\n    }\n\n");
    }

    out.push_str("}\n");
    out
}

/// Export the visible `Scene` into Pixar OpenUSD ASCII (`.usda`) format on disk,
/// writing sidecar PNG texture maps (`textures/tex_*.png`) for any bound `UsdUVTexture` channels.
pub fn export_usda(scene: &Scene, path: &Path) -> Result<(), IoError> {
    let out = export_usda_string(scene);
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out)?;

    let mut written: Vec<TextureId> = Vec::new();
    for mat in scene.materials.values() {
        for tid in [
            mat.albedo_texture,
            mat.normal_texture,
            mat.metallic_roughness_texture,
            mat.emissive_texture,
        ]
        .into_iter()
        .flatten()
        {
            if written.contains(&tid) {
                continue;
            }
            if let Some(tex) = scene.textures.get(&tid)
                && let Ok(png) = crate::png_enc::encode_rgba8_png(tex.width, tex.height, &tex.pixels)
            {
                let dst = if parent.as_os_str().is_empty() {
                    Path::new(&usd_tex_rel_path(tid, tex)).to_path_buf()
                } else {
                    parent.join(usd_tex_rel_path(tid, tex))
                };
                if let Some(tp) = dst.parent() {
                    let _ = std::fs::create_dir_all(tp);
                }
                std::fs::write(dst, png)?;
                written.push(tid);
            }
        }
    }
    Ok(())
}

/// Import an OpenUSD ASCII (`.usda`) string into `scene`, reconstructing meshes (with ear-clipping
/// triangulation for concave/convex N-gons), transforms, and `UsdPreviewSurface` materials.
/// Guaranteed zero panics on empty, non-manifold, or malformed `.usda` inputs.
pub fn import_usda_str(scene: &mut Scene, text: &str) -> Result<Vec<EntityId>, IoError> {
    import_usda_inner(scene, text, None)
}

fn import_usda_inner(
    scene: &mut Scene,
    text: &str,
    base_dir: Option<&Path>,
) -> Result<Vec<EntityId>, IoError> {
    let mut created = Vec::new();
    let mut mat_by_path: Vec<(String, MaterialId)> = Vec::new();
    let mut loaded_tex: Vec<(String, bool, TextureId)> = Vec::new();
    let header_slice = text.split("def ").next().unwrap_or(text);
    let usd_fps = parse_scalar(header_slice, "timeCodesPerSecond")
        .or_else(|| parse_scalar(header_slice, "framesPerSecond"))
        .map(|f| finite_or(f, 30.0).clamp(1.0, 240.0))
        .unwrap_or(30.0);
    if let Some(end_tc) = parse_scalar(header_slice, "endTimeCode")
        && end_tc > 0.0
    {
        scene.animation.fps = usd_fps;
        scene.animation.duration = scene.animation.duration.max(end_tc / usd_fps);
    }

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
            if let Some(ot) = parse_scalar(block, "inputs:opacityThreshold") {
                let ot = finite_or(ot, 0.5).clamp(0.0, 1.0);
                if ot > 0.0 {
                    mat.alpha_mode = AlphaMode::Mask;
                    mat.alpha_cutoff = ot;
                }
            }
            let explicit_blend = parse_quoted_token(block, "bary:alphaMode") == Some("blend");
            let has_opacity_tex = parse_rel_path(block, "inputs:opacity.connect").is_some();
            if (explicit_blend || has_opacity_tex) && mat.alpha_mode == AlphaMode::Opaque {
                mat.alpha_mode = AlphaMode::Blend;
            }
            if let Some(op) = parse_scalar(block, "inputs:opacity") {
                let op = finite_or(op, 1.0).clamp(0.0, 1.0);
                if mat.alpha_mode == AlphaMode::Mask || mat.alpha_mode == AlphaMode::Blend {
                    mat.base_color[3] = op;
                } else if op < 0.999 {
                    mat.transmission = ((1.0 - op) / 0.85).clamp(0.0, 1.0);
                }
            }
            if let Some(tr) = parse_scalar(block, "bary:transmission") {
                mat.transmission = finite_or(tr, 0.0).clamp(0.0, 1.0);
            }
            if let Some(u) = parse_scalar(block, "bary:unlit")
                && u > 0.5
            {
                mat.unlit = true;
            }
            if let Some(s) = parse_scalar(block, "bary:subsurface") {
                mat.subsurface = finite_or(s, 0.0).clamp(0.0, 1.0);
            }
            if let Some(sc) = parse_tuple3(block, "bary:subsurfaceColor") {
                mat.subsurface_color = [sc[0].clamp(0.0, 1.0), sc[1].clamp(0.0, 1.0), sc[2].clamp(0.0, 1.0)];
            }
            if let Some(sr) = parse_tuple3(block, "bary:subsurfaceRadius") {
                mat.subsurface_radius = [sr[0].max(0.0), sr[1].max(0.0), sr[2].max(0.0)];
            }
            if let Some(cc) = parse_scalar(block, "inputs:clearcoat") {
                mat.clearcoat = finite_or(cc, 0.0).clamp(0.0, 1.0);
            }
            if let Some(ccr) = parse_scalar(block, "inputs:clearcoatRoughness") {
                mat.clearcoat_roughness = finite_or(ccr, 0.1).clamp(0.01, 1.0);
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
            // Parse child `UsdUVTexture` shaders and wire connected 2D PBR maps when on-disk assets resolve
            if let Some(dir) = base_dir {
                let mut uv_tex: Vec<(String, String, bool)> = Vec::new();
                let mut sc = 0usize;
                while let Some(rest) = block.get(sc..)
                    && let Some(pos) = rest.find("def Shader \"")
                {
                    let ns = sc + pos + "def Shader \"".len();
                    let Some(ntail) = block.get(ns..) else { break };
                    let Some(ne_rel) = ntail.find('"') else { break };
                    let sname = ntail.get(..ne_rel).unwrap_or("").to_string();
                    if let Some((sblock, send)) = extract_brace_block(block, ns + ne_rel) {
                        if parse_quoted_token(sblock, "info:id") == Some("UsdUVTexture")
                            && let Some(file_ref) = parse_asset_path(sblock, "inputs:file")
                        {
                            let is_srgb = parse_quoted_token(sblock, "inputs:sourceColorSpace")
                                .is_none_or(|cs| cs.eq_ignore_ascii_case("srgb"));
                            uv_tex.push((sname, file_ref.to_string(), is_srgb));
                        }
                        sc = send;
                    } else {
                        break;
                    }
                }
                if !uv_tex.is_empty() {
                    let mut bind_chan = |connect_key: &str, default_srgb: bool| -> Option<TextureId> {
                        let rel = parse_rel_path(block, connect_key)?;
                        let shader_part = rel.rsplit('/').next()?.split('.').next()?;
                        let (_, file_ref, cs_srgb) = uv_tex.iter().find(|(n, _, _)| n == shader_part)?;
                        let full = if Path::new(file_ref).is_relative() {
                            dir.join(file_ref)
                        } else {
                            Path::new(file_ref).to_path_buf()
                        };
                        let key = full.to_string_lossy().into_owned();
                        let srgb = default_srgb && *cs_srgb;
                        if let Some(&(_, _, tid)) = loaded_tex.iter().find(|(k, s, _)| k == &key && *s == srgb) {
                            return Some(tid);
                        }
                        let img = image::open(&full).ok()?.to_rgba8();
                        let (w, h) = img.dimensions();
                        let tname = full
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or(shader_part)
                            .to_string();
                        let tid = scene.add_texture(TextureData {
                            id: TextureId(0),
                            name: tname,
                            width: w,
                            height: h,
                            srgb,
                            pixels: img.into_raw(),
                            generation: 1,
                        });
                        loaded_tex.push((key, srgb, tid));
                        Some(tid)
                    };
                    mat.albedo_texture = bind_chan("inputs:diffuseColor.connect", true);
                    mat.normal_texture = bind_chan("inputs:normal.connect", false);
                    mat.metallic_roughness_texture = bind_chan("inputs:roughness.connect", false)
                        .or_else(|| bind_chan("inputs:metallic.connect", false));
                    mat.emissive_texture = bind_chan("inputs:emissiveColor.connect", true);
                }
            }
            let mid = scene.add_material(mat);
            mat_by_path.push((format!("/World/Materials/{mname}"), mid));
            mat_by_path.push((mname, mid));
            cursor = end_idx;
        } else {
            break;
        }
    }

    // Record byte ranges of prototype containers (`def Scope "Prototypes"`, `def PointInstancer`)
    // so meshes defined inside them act as shared instancer prototypes rather than standalone entities.
    let mut proto_ranges: Vec<(usize, usize)> = Vec::new();
    for marker in ["def Scope \"Prototypes\"", "def PointInstancer \""] {
        let mut sc = 0usize;
        while sc < text.len()
            && let Some(pos) = text[sc..].find(marker)
        {
            let start = sc + pos;
            if let Some((_, end_idx)) = extract_brace_block(text, start + marker.len()) {
                proto_ranges.push((start, end_idx));
                sc = end_idx;
            } else {
                break;
            }
        }
    }

    // Pass 2: Parse `def Mesh "<name>"` blocks (standalone entities + shared prototypes)
    cursor = 0;
    let default_mat = scene.materials.keys().next().copied();
    let mut proto_meshes: Vec<(String, MeshId, Option<MaterialId>)> = Vec::new();
    while cursor < text.len()
        && let Some(pos) = text[cursor..].find("def Mesh \"")
    {
        let start = cursor + pos;
        let is_prototype = proto_ranges.iter().any(|&(a, b)| start > a && start < b);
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
            let display_colors = parse_vec3_array(block, "primvars:displayColor");
            let display_opacities = parse_float_array(block, "primvars:displayOpacity");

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
                            let mut v = Vertex::new(
                                points[i],
                                normals.get(i).copied().unwrap_or(Vec3::Y),
                                uvs.get(i).copied().unwrap_or(Vec2::ZERO),
                            );
                            if let Some(&dc) = display_colors.get(i) {
                                v.color[0] = finite_or(dc.x, 1.0).clamp(0.0, 1.0);
                                v.color[1] = finite_or(dc.y, 1.0).clamp(0.0, 1.0);
                                v.color[2] = finite_or(dc.z, 1.0).clamp(0.0, 1.0);
                            }
                            if let Some(&op) = display_opacities.get(i) {
                                v.color[3] = finite_or(op, 1.0).clamp(0.0, 1.0);
                            }
                            v
                        })
                        .collect();
                    let mut mesh = TriMesh::from_parts(verts, tri_indices);
                    if normals.len() < points.len() {
                        mesh.recompute_normals();
                    }

                    let tf = parse_xform_op(block, [0.0, 0.0, 0.0]);

                    let bound_mat = parse_rel_path(block, "material:binding")
                        .and_then(|p| mat_by_path.iter().rev().find(|(k, _)| k == &p).map(|&(_, v)| v))
                        .or(default_mat);
                    if let Some(mid) = bound_mat
                        && parse_bool(block, "doubleSided") == Some(true)
                        && let Some(m) = scene.materials.get_mut(&mid)
                    {
                        m.double_sided = true;
                    }

                    let mesh_id = scene.add_mesh(format!("{ename}_Mesh"), mesh);
                    proto_meshes.push((ename.clone(), mesh_id, bound_mat));
                    if !is_prototype {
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
                        // Import optional `timeSamples` keyframe animation tracks
                        for (attr_key, target) in [
                            ("xformOp:translate.timeSamples", TrackTarget::EntityTranslation { entity_id: eid }),
                            ("xformOp:rotateXYZ.timeSamples", TrackTarget::EntityRotationEuler { entity_id: eid }),
                            ("xformOp:scale.timeSamples", TrackTarget::EntityScale { entity_id: eid }),
                        ] {
                            let samples = parse_vec3_time_samples(block, attr_key);
                            for (tc, vals) in samples {
                                let sec = (tc / usd_fps).max(0.0);
                                scene.animation.add_keyframe(
                                    target.clone(),
                                    Keyframe {
                                        time: sec,
                                        value: [vals[0], vals[1], vals[2], 0.0],
                                        interpolation: InterpolationMode::Linear,
                                    },
                                );
                            }
                        }
                    }
                }
            }
            cursor = end_idx;
        } else {
            break;
        }
    }

    // Pass 2b: Parse `def PointInstancer "<name>"` blocks into shared-`MeshId` entities
    cursor = 0;
    while cursor < text.len()
        && let Some(pos) = text[cursor..].find("def PointInstancer \"")
    {
        let name_start = cursor + pos + "def PointInstancer \"".len();
        let Some(name_end_rel) = text[name_start..].find('"') else {
            break;
        };
        let iname = text[name_start..name_start + name_end_rel].to_string();
        if let Some((block, end_idx)) = extract_brace_block(text, name_start + name_end_rel) {
            let rels = parse_rel_paths(block, "prototypes");
            let resolved: Vec<(MeshId, Option<MaterialId>)> = rels
                .iter()
                .filter_map(|p| {
                    let leaf = p.rsplit('/').next().unwrap_or(p.as_str());
                    proto_meshes
                        .iter()
                        .rev()
                        .find(|(n, _, _)| n == leaf || n == p)
                        .map(|&(_, mid, mat)| (mid, mat))
                })
                .collect();
            if !resolved.is_empty() {
                let parent_mat = parse_xform_op(block, [0.0, 0.0, 0.0]).to_mat4();

                let positions = parse_vec3_array(block, "positions");
                let proto_indices = parse_int_array(block, "protoIndices");
                let orientations = parse_quat_array(block, "orientations");
                let scales = parse_vec3_array(block, "scales");

                for (i, &pos) in positions.iter().enumerate() {
                    let p_idx = if proto_indices.is_empty() {
                        0usize
                    } else if let Some(&raw) = proto_indices.get(i) {
                        if raw < 0 {
                            continue;
                        }
                        raw as usize
                    } else {
                        continue;
                    };
                    let Some(&(mesh_id, bound_mat)) = resolved.get(p_idx) else {
                        continue;
                    };
                    let rot = orientations.get(i).copied().unwrap_or(Quat::IDENTITY);
                    let scl = scales.get(i).copied().unwrap_or(Vec3::ONE);
                    let local = Transform {
                        translation: pos,
                        rotation: rot,
                        scale: scl,
                    }
                    .sanitized();
                    let world = Transform::from_mat4(parent_mat * local.to_mat4()).sanitized();
                    let eid = scene.alloc_entity_id();
                    scene.entities.insert(
                        eid,
                        Entity {
                            id: eid,
                            name: format!("{iname}_{i}"),
                            parent: None,
                            transform: world,
                            mesh_id: Some(mesh_id),
                            material_id: bound_mat,
                            primitive: None,
                            geo_node_graph: None,
                            rig: None,
                            rigid_body: None,
                            cloth: None,
                            visible: true,
                            locked: false,
                            tags: vec!["imported".into(), "usd".into(), "instanced".into()],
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

    // Pass 3: Parse UsdLux lights (`DistantLight`, `SphereLight` + optional `ShapingAPI`, `RectLight`, `DiskLight`)
    for (prefix, base_kind) in [
        ("def DistantLight \"", LightKind::Directional),
        ("def SphereLight \"", LightKind::Point),
        ("def RectLight \"", LightKind::RectArea),
        ("def DiskLight \"", LightKind::DiskArea),
    ] {
        let mut lcur = 0usize;
        while lcur < text.len()
            && let Some(pos) = text[lcur..].find(prefix)
        {
            let name_start = lcur + pos + prefix.len();
            let Some(name_end_rel) = text[name_start..].find('"') else {
                break;
            };
            let lname = text[name_start..name_start + name_end_rel].to_string();
            if let Some((block, end_idx)) = extract_brace_block(text, name_start + name_end_rel) {
                let tf = parse_xform_op(block, [0.0, 0.0, 0.0]);
                let t = tf.translation.to_array();
                let dir = (tf.rotation * Vec3::NEG_Z).normalize_or(Vec3::NEG_Y);
                let up = (tf.rotation * Vec3::Y).normalize_or(Vec3::Y);
                let color = parse_tuple3(block, "inputs:color")
                    .map(|c| [finite_or(c[0], 1.0).clamp(0.0, 10.0), finite_or(c[1], 1.0).clamp(0.0, 10.0), finite_or(c[2], 1.0).clamp(0.0, 10.0)])
                    .unwrap_or([1.0, 1.0, 1.0]);
                let raw_intensity = parse_scalar(block, "inputs:intensity")
                    .map(|v| finite_or(v, 1.0).max(0.0))
                    .unwrap_or(1.0);
                let exposure_mult = parse_scalar(block, "inputs:exposure")
                    .map(|e| 2.0f32.powf(finite_or(e, 0.0).clamp(-12.0, 12.0)))
                    .unwrap_or(1.0);
                let intensity = raw_intensity * exposure_mult;
                let mut kind = base_kind;
                let mut inner_cone_deg = 25.0f32;
                let mut outer_cone_deg = 45.0f32;
                let mut spread_deg = 180.0f32;
                if let Some(cone) = parse_scalar(block, "inputs:shaping:cone:angle") {
                    if base_kind == LightKind::Point {
                        kind = LightKind::Spot;
                        outer_cone_deg = finite_or(cone, 45.0).clamp(1.0, 89.0);
                        let softness = parse_scalar(block, "inputs:shaping:cone:softness")
                            .map(|s| finite_or(s, 0.25).clamp(0.0, 1.0))
                            .unwrap_or(0.25);
                        inner_cone_deg = (outer_cone_deg * (1.0 - softness)).clamp(0.0, outer_cone_deg);
                    } else if matches!(base_kind, LightKind::RectArea | LightKind::DiskArea) {
                        spread_deg = (finite_or(cone, 90.0) * 2.0).clamp(5.0, 180.0);
                    }
                }
                let size = match kind {
                    LightKind::RectArea => [
                        parse_scalar(block, "inputs:width").unwrap_or(1.0).clamp(0.01, 200.0),
                        parse_scalar(block, "inputs:height").unwrap_or(1.0).clamp(0.01, 200.0),
                    ],
                    LightKind::DiskArea => {
                        let d = (parse_scalar(block, "inputs:radius").unwrap_or(0.5) * 2.0).clamp(0.01, 200.0);
                        [d, d]
                    }
                    LightKind::Point | LightKind::Spot => {
                        let rad = parse_scalar(block, "inputs:radius").unwrap_or(0.1).clamp(0.01, 50.0);
                        [rad, rad]
                    }
                    LightKind::Directional => [1.0, 1.0],
                };
                let lid = scene.alloc_light_id();
                scene.lights.insert(lid, Light {
                    id: lid,
                    name: lname,
                    kind,
                    position: Vec3::from_array(t),
                    direction: dir,
                    color,
                    intensity,
                    unit: bary_scene::LightUnit::Legacy,
                    range: 25.0,
                    inner_cone_deg,
                    outer_cone_deg,
                    cast_shadows: true,
                    enabled: true,
                    size,
                    up,
                    spread_deg,
                    visible_to_camera: false,
                });
                lcur = end_idx;
            } else {
                break;
            }
        }
    }

    // Pass 3b: Parse UsdLux `def DomeLight "<name>"` (HDRI panorama + ambient intensity/tint)
    if let Some(pos) = text.find("def DomeLight \"")
        && let Some(after) = text.get(pos + "def DomeLight \"".len()..)
        && let Some(name_end_rel) = after.find('"')
        && let Some((block, _)) = extract_brace_block(text, pos + "def DomeLight \"".len() + name_end_rel)
    {
            let raw_int = parse_scalar(block, "inputs:intensity")
                .map(|v| finite_or(v, 1.0).max(0.0))
                .unwrap_or(1.0);
            let exp_mult = parse_scalar(block, "inputs:exposure")
                .map(|e| 2.0f32.powf(finite_or(e, 0.0).clamp(-12.0, 12.0)))
                .unwrap_or(1.0);
            scene.environment.ambient_intensity = (raw_int * exp_mult).clamp(0.0, 64.0);
            if let Some(asset) = parse_asset_path(block, "inputs:texture:file")
                && !asset.is_empty()
            {
                scene.environment.hdri_path = Some(asset.to_string());
            } else if let Some(col) = parse_tuple3(block, "inputs:color") {
                let c = [
                    finite_or(col[0], 1.0).clamp(0.0, 4.0),
                    finite_or(col[1], 1.0).clamp(0.0, 4.0),
                    finite_or(col[2], 1.0).clamp(0.0, 4.0),
                ];
                scene.environment.sky_horizon = c;
                scene.environment.sky_zenith = [c[0] * 0.65, c[1] * 0.65, c[2] * 0.65];
            }
            if let Some(rot_y) = parse_scalar(block, "xformOp:rotateY")
                .or_else(|| parse_tuple3(block, "xformOp:rotateXYZ").map(|r| r[1]))
                && rot_y.is_finite()
            {
                scene.environment.background_rotation = rot_y.to_radians();
            }
    }

    // Pass 4: Parse primary `def Camera "<name>"` block into active camera
    if let Some(pos) = text.find("def Camera \"") {
        let name_start = pos + "def Camera \"".len();
        if let Some(name_end_rel) = text[name_start..].find('"') {
            let cname = text[name_start..name_start + name_end_rel].to_string();
            if let Some((block, _)) = extract_brace_block(text, name_start + name_end_rel) {
                let tf = parse_xform_op(block, [6.0, 4.5, 7.5]);
                let t = tf.translation.to_array();
                let fwd = (tf.rotation * Vec3::NEG_Z).normalize_or(Vec3::NEG_Z);
                let up = (tf.rotation * Vec3::Y).normalize_or(Vec3::Y);
                let focal = parse_scalar(block, "focalLength").unwrap_or(28.97).max(1.0);
                let horiz_ap = parse_scalar(block, "horizontalAperture").unwrap_or(36.0).max(0.01);
                let vert_ap = parse_scalar(block, "verticalAperture").unwrap_or(24.0).max(0.01);
                let is_ortho = parse_quoted_token(block, "projection")
                    .is_some_and(|p| p.eq_ignore_ascii_case("orthographic"));
                let fov_y_deg = (2.0 * (vert_ap * 0.5 / focal).atan()).to_degrees().clamp(5.0, 150.0);
                let cam = scene.active_camera_mut();
                cam.name = cname;
                cam.position = Vec3::from_array(t);
                cam.target = cam.position + fwd * 5.0;
                cam.up = up;
                cam.fov_y_deg = fov_y_deg;
                cam.ortho_half_height = if is_ortho { (vert_ap / 20.0).max(1e-3) } else { 0.0 };
                cam.shift_x = parse_scalar(block, "horizontalApertureOffset")
                    .map(|v| (v / horiz_ap).clamp(-2.0, 2.0))
                    .unwrap_or(0.0);
                cam.shift_y = parse_scalar(block, "verticalApertureOffset")
                    .map(|v| (v / vert_ap).clamp(-2.0, 2.0))
                    .unwrap_or(0.0);
                if let Some((near, far)) = parse_tuple2(block, "clippingRange") {
                    cam.near = near.clamp(1e-4, 100.0);
                    cam.far = far.max(cam.near + 0.1);
                }
                cam.dof_focus_distance = parse_scalar(block, "focusDistance")
                    .filter(|&v| v > 1e-3)
                    .unwrap_or(0.0);
                cam.dof_aperture = parse_scalar(block, "fStop")
                    .filter(|&v| v > 1e-3)
                    .map(|f_stop| bary_scene::Camera::f_stop_to_aperture_radius(f_stop, focal))
                    .unwrap_or(0.0);
            }
        }
    }

    scene.bump_version();
    Ok(created)
}

/// Import an OpenUSD ASCII (`.usda`) file from disk into `scene`, resolving relative
/// `UsdUVTexture` 2D PBR maps and `UsdLuxDomeLight` `@env.hdr@` references against the `.usda` directory.
pub fn import_usda(scene: &mut Scene, path: &Path) -> Result<Vec<EntityId>, IoError> {
    let text = std::fs::read_to_string(path)?;
    let ids = import_usda_inner(scene, &text, path.parent())?;
    if let Some(ref rel) = scene.environment.hdri_path {
        let p = Path::new(rel);
        if p.is_relative()
            && let Some(parent) = path.parent()
        {
            let joined = parent.join(p);
            if joined.exists() {
                scene.environment.hdri_path = Some(joined.to_string_lossy().into_owned());
            }
        }
    }
    Ok(ids)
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

#[inline(never)]
fn parse_scalar(block: &str, key: &str) -> Option<f32> {
    let mut search = block;
    while let Some(idx) = search.find(key) {
        let after = search.get(idx + key.len()..)?;
        if after.starts_with(|c: char| c.is_ascii_whitespace() || c == '=') {
            let eq = after.find('=')?;
            let line = after.get(eq + 1..)?.lines().next()?.trim();
            let v: f32 = line.split_whitespace().next()?.parse().ok()?;
            return v.is_finite().then_some(v);
        }
        search = after;
    }
    None
}

#[inline(never)]
fn parse_delimited_token<'a>(block: &'a str, key: &str, delim: char) -> Option<&'a str> {
    let mut search = block;
    while let Some(idx) = search.find(key) {
        let after = search.get(idx + key.len()..)?;
        if after.starts_with(|c: char| c.is_ascii_whitespace() || c == '=') {
            let eq = after.find('=')?;
            let line = after.get(eq + 1..)?.lines().next()?;
            let q0 = line.find(delim)?;
            let rest = line.get(q0 + 1..)?;
            let q1 = rest.find(delim)?;
            return Some(rest.get(..q1)?.trim());
        }
        search = after;
    }
    None
}

#[inline]
fn parse_quoted_token<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    parse_delimited_token(block, key, '"')
}

#[inline]
fn parse_asset_path<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    parse_delimited_token(block, key, '@')
}

#[inline(never)]
fn parse_float_array(block: &str, key: &str) -> Vec<f32> {
    let Some(inner) = parse_bracket_slice(block, key) else {
        return Vec::new();
    };
    inner
        .split(',')
        .filter_map(|s| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect()
}

#[inline(never)]
fn parse_bool(block: &str, key: &str) -> Option<bool> {
    let idx = block.find(key)?;
    let after = &block[idx + key.len()..];
    let eq = after.find('=')?;
    let tok = after[eq + 1..].lines().next()?.split_whitespace().next()?;
    match tok {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

#[inline(never)]
fn parse_paren_nums(block: &str, key: &str) -> Option<Vec<f32>> {
    let mut search = block;
    while let Some(idx) = search.find(key) {
        let after = search.get(idx + key.len()..)?;
        if after.starts_with(|c: char| c.is_ascii_whitespace() || c == '=') {
            let line = after.lines().next()?;
            let p0 = line.find('(')?;
            let tail = line.get(p0 + 1..)?;
            let p1 = tail.find(')')?;
            let inner = tail.get(..p1)?;
            return Some(
                inner
                    .split(',')
                    .filter_map(|s| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
                    .collect(),
            );
        }
        search = after;
    }
    None
}

fn parse_tuple2(block: &str, key: &str) -> Option<(f32, f32)> {
    let nums = parse_paren_nums(block, key)?;
    Some((*nums.first()?, *nums.get(1)?))
}

#[inline(never)]
fn parse_tuple3(block: &str, key: &str) -> Option<[f32; 3]> {
    let nums = parse_paren_nums(block, key)?;
    Some([*nums.first()?, *nums.get(1)?, *nums.get(2)?])
}

#[inline(never)]
fn parse_rel_path(block: &str, key: &str) -> Option<String> {
    let mut search = block;
    while let Some(idx) = search.find(key) {
        let after = search.get(idx + key.len()..)?;
        if after.starts_with(|c: char| c.is_ascii_whitespace() || c == '=') {
            let line = after.lines().next()?;
            let a = line.find('<')?;
            let tail = line.get(a + 1..)?;
            let b = tail.find('>')?;
            return Some(tail.get(..b)?.to_string());
        }
        search = after;
    }
    None
}

fn parse_rel_paths(block: &str, key: &str) -> Vec<String> {
    if let Some(inner) = parse_bracket_slice(block, key) {
        let mut out = Vec::new();
        let mut cur = inner;
        while let Some(a) = cur.find('<') {
            let Some(tail) = cur.get(a + 1..) else { break };
            let Some(b) = tail.find('>') else { break };
            if let Some(p) = tail.get(..b) {
                out.push(p.trim().to_string());
            }
            cur = tail.get(b + 1..).unwrap_or("");
        }
        return out;
    }
    parse_rel_path(block, key).into_iter().collect()
}

fn parse_tuple_arr(block: &str, key: &str, arity: usize) -> Vec<[f32; 4]> {
    let Some(inner) = parse_bracket_slice(block, key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cur = inner;
    while let Some(a) = cur.find('(') {
        let Some(tail) = cur.get(a + 1..) else { break };
        let Some(b) = tail.find(')') else { break };
        let Some(seg) = tail.get(..b) else { break };
        let mut buf = [0.0f32; 4];
        let mut n = 0usize;
        for tok in seg.split(',') {
            if n < arity
                && let Ok(v) = tok.trim().parse::<f32>()
            {
                buf[n] = v;
                n += 1;
            }
        }
        if n == arity {
            out.push(buf);
        }
        cur = tail.get(b + 1..).unwrap_or("");
    }
    out
}

/// Parse Pixar OpenUSD scalar-first `quath[]`/`quatf[]`/`quatd[]` orientation arrays `(w, x, y, z)`.
fn parse_quat_array(block: &str, key: &str) -> Vec<Quat> {
    parse_tuple_arr(block, key, 4)
        .into_iter()
        .map(|[w, x, y, z]| {
            if w.is_finite() && x.is_finite() && y.is_finite() && z.is_finite() {
                let raw = Quat::from_xyzw(x, y, z, w);
                if raw.length_squared() > 1e-12 {
                    return raw.normalize();
                }
            }
            Quat::IDENTITY
        })
        .collect()
}

fn parse_bracket_slice<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    let idx = block.find(key)?;
    let after = block.get(idx + key.len()..)?;
    let eq = after.find('=')?;
    let rest = after.get(eq + 1..)?;
    let b0 = rest.find('[')?;
    let tail = rest.get(b0 + 1..)?;
    let b1 = tail.find(']')?;
    tail.get(..b1)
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
    parse_tuple_arr(block, key, 3)
        .into_iter()
        .map(|[x, y, z, _]| {
            if x.is_finite() && y.is_finite() && z.is_finite() {
                Vec3::new(x, y, z)
            } else {
                Vec3::ZERO
            }
        })
        .collect()
}

fn parse_vec2_array(block: &str, key: &str) -> Vec<Vec2> {
    parse_tuple_arr(block, key, 2)
        .into_iter()
        .map(|[x, y, _, _]| {
            if x.is_finite() && y.is_finite() {
                Vec2::new(x, y)
            } else {
                Vec2::ZERO
            }
        })
        .collect()
}

fn parse_vec3_time_samples(block: &str, key: &str) -> Vec<(f32, [f32; 3])> {
    let Some(idx) = block.find(key) else {
        return Vec::new();
    };
    let Some((inner, _)) = extract_brace_block(block, idx + key.len()) else {
        return Vec::new();
    };
    let mut samples = Vec::new();
    for line in inner.lines() {
        let Some((lhs, rhs)) = line.split_once(':') else {
            continue;
        };
        let Ok(tc) = lhs.trim().parse::<f32>() else {
            continue;
        };
        if !tc.is_finite() {
            continue;
        }
        let Some(p0) = rhs.find('(') else { continue };
        let Some(p1) = rhs[p0..].find(')') else { continue };
        let nums: Vec<f32> = rhs[p0 + 1..p0 + p1]
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect();
        if nums.len() >= 3 {
            samples.push((tc, [nums[0], nums[1], nums[2]]));
        }
    }
    samples
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;

    #[test]
    fn usda_keyframe_time_samples_roundtrip() {
        let mut scene = Scene::new_empty("UsdAnimScene");
        scene.animation.fps = 24.0;
        scene.animation.duration = 2.0;
        let eid = scene.create_primitive_entity(
            "GearRotor",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::IDENTITY,
            None,
            vec![],
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityTranslation { entity_id: eid },
            Keyframe { time: 0.0, value: [0.0, 0.5, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityTranslation { entity_id: eid },
            Keyframe { time: 2.0, value: [4.0, 2.5, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 0.0, value: [0.0, 0.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 2.0, value: [0.0, 180.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );

        let usda = export_usda_string(&scene);
        assert!(usda.contains("timeCodesPerSecond = 24.0000"));
        assert!(usda.contains("endTimeCode = 48.0000"));
        assert!(usda.contains("xformOp:translate.timeSamples"));
        assert!(usda.contains("xformOp:rotateXYZ.timeSamples"));

        let mut imported = Scene::new_empty("Reimported");
        let ids = import_usda_str(&mut imported, &usda).expect("import animated usda");
        assert_eq!(ids.len(), 1);
        assert_eq!(imported.animation.tracks.len(), 2);
        assert!((imported.animation.fps - 24.0).abs() < 1e-3);
        imported.evaluate_animation(1.0);
        let ent = imported.entities.get(&ids[0]).unwrap();
        assert!((ent.transform.translation.x - 2.0).abs() < 1e-3);
        assert!((ent.transform.translation.y - 1.5).abs() < 1e-3);
        assert!((ent.transform.euler_deg().y - 90.0).abs() < 0.25);
    }

    #[test]
    fn usda_vertex_colors_orthographic_lens_shift_and_gridded_softbox_roundtrip() {
        let mut scene = Scene::new_empty("UsdProductionParity");
        scene.lights.clear();

        // 1. Vertex-colored triangle (`primvars:displayColor` & `primvars:displayOpacity`)
        let mut v0 = Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Z, Vec2::ZERO);
        v0.color = [1.0, 0.15, 0.1, 1.0];
        let mut v1 = Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Z, Vec2::X);
        v1.color = [0.1, 0.95, 0.2, 0.65];
        let mut v2 = Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Z, Vec2::Y);
        v2.color = [0.2, 0.25, 1.0, 0.4];
        let mesh = TriMesh::from_parts(vec![v0, v1, v2], vec![0, 1, 2]);
        let mid = scene.add_mesh("ColorTri_Mesh", mesh);
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            Entity {
                id: eid,
                name: "ColorTri".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(mid),
                material_id: None,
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

        // 2. Gridded studio RectArea softbox (`spread_deg = 95`)
        let mut rect = Light::rect_area(
            bary_scene::LightId(1),
            "KeyGridSoftbox",
            Vec3::new(2.0, 3.0, 2.0),
            Vec3::ZERO,
            [2.4, 1.6],
            [1.0, 0.96, 0.9],
            14.0,
            false,
        );
        rect.spread_deg = 95.0;
        scene.lights.insert(rect.id, rect);

        // 3. CAD orthographic camera with architectural lens shift
        let cam = scene.active_camera_mut();
        cam.ortho_half_height = 4.25;
        cam.shift_x = 0.12;
        cam.shift_y = -0.18;

        let usda = export_usda_string(&scene);
        assert!(usda.contains("primvars:displayColor"));
        assert!(usda.contains("primvars:displayOpacity"));
        assert!(usda.contains("token projection = \"orthographic\""));
        assert!(usda.contains("horizontalApertureOffset"));
        assert!(usda.contains("verticalApertureOffset"));
        assert!(usda.contains("inputs:shaping:cone:angle = 47.5000"));

        let mut restored = Scene::new_empty("UsdRestored");
        restored.lights.clear();
        let ids = import_usda_str(&mut restored, &usda).expect("import usda parity");
        assert_eq!(ids.len(), 1);
        let rm = &restored.meshes[&restored.entities[&ids[0]].mesh_id.unwrap()].mesh;
        assert!((rm.vertices[0].color[0] - 1.0).abs() < 1e-3);
        assert!((rm.vertices[1].color[1] - 0.95).abs() < 1e-3);
        assert!((rm.vertices[1].color[3] - 0.65).abs() < 1e-3);
        assert!((rm.vertices[2].color[2] - 1.0).abs() < 1e-3);
        assert!((rm.vertices[2].color[3] - 0.4).abs() < 1e-3);

        let r_rect = restored.lights.values().find(|l| l.kind == LightKind::RectArea).expect("rect light");
        assert!((r_rect.size[0] - 2.4).abs() < 1e-3 && (r_rect.size[1] - 1.6).abs() < 1e-3);
        assert!((r_rect.spread_deg - 95.0).abs() < 1e-2);

        let r_cam = restored.active_camera();
        assert!(r_cam.is_orthographic());
        assert!((r_cam.ortho_half_height - 4.25).abs() < 1e-3);
        assert!((r_cam.shift_x - 0.12).abs() < 1e-3);
        assert!((r_cam.shift_y - (-0.18)).abs() < 1e-3);
    }

    #[test]
    fn usda_domelight_hdri_and_usdlux_exposure_roundtrip() {
        let mut scene = Scene::new_empty("UsdDome");
        scene.lights.clear();
        scene.environment.hdri_path = Some("studio_4k.hdr".into());
        scene.environment.ambient_intensity = 1.75;
        scene.environment.background_rotation = std::f32::consts::FRAC_PI_3; // 60 deg

        let usda = export_usda_string(&scene);
        assert!(usda.contains("def DomeLight \"EnvironmentDome\""));
        assert!(usda.contains("asset inputs:texture:file = @studio_4k.hdr@"));
        assert!(usda.contains("token inputs:texture:format = \"latlong\""));
        assert!(usda.contains("xformOp:rotateY"));

        let mut restored = Scene::new_empty("UsdDomeRestored");
        import_usda_str(&mut restored, &usda).expect("import DomeLight usda");
        assert_eq!(restored.environment.hdri_path.as_deref(), Some("studio_4k.hdr"));
        assert!((restored.environment.ambient_intensity - 1.75).abs() < 1e-3);
        assert!((restored.environment.background_rotation - std::f32::consts::FRAC_PI_3).abs() < 1e-3);

        // Verify UsdLux `inputs:exposure` EV scaling (2^exposure) on both DomeLight and RectLight
        let solaris_usda = r#"#usda 1.0
def Xform "World" {
    def DomeLight "SkyDome" {
        float inputs:intensity = 1.5
        float inputs:exposure = 1.0
        color3f inputs:color = (0.4, 0.6, 0.9)
    }
    def RectLight "KeySoftbox" {
        float inputs:intensity = 2.0
        float inputs:exposure = 3.0
        float inputs:width = 2.0
        float inputs:height = 1.0
    }
}
"#;
        let mut ev_scene = Scene::new_empty("UsdExposure");
        ev_scene.lights.clear();
        import_usda_str(&mut ev_scene, solaris_usda).expect("import Solaris EV usda");
        assert!((ev_scene.environment.ambient_intensity - 3.0).abs() < 1e-3);
        assert!((ev_scene.environment.sky_horizon[2] - 0.9).abs() < 1e-3);
        let key = ev_scene.lights.values().find(|l| l.kind == LightKind::RectArea).expect("rect light");
        assert!((key.intensity - 16.0).abs() < 1e-3, "2.0 * 2^3 must equal 16.0, got {}", key.intensity);
    }

    #[test]
    fn usda_uv_texture_2d_pbr_roundtrip() {
        let mut scene = Scene::new_empty("UsdPbrTex");
        let alb_id = scene.add_texture(TextureData {
            id: TextureId(0),
            name: "CheckerAlbedo".into(),
            width: 2,
            height: 2,
            srgb: true,
            pixels: vec![
                240, 40, 40, 255, 40, 220, 60, 255,
                40, 80, 240, 255, 250, 230, 50, 255,
            ],
            generation: 1,
        });
        let nrm_id = scene.add_texture(TextureData {
            id: TextureId(0),
            name: "BumpNormal".into(),
            width: 2,
            height: 2,
            srgb: false,
            pixels: [128, 128, 255, 255].repeat(4),
            generation: 1,
        });
        let mr_id = scene.add_texture(TextureData {
            id: TextureId(0),
            name: "PackedORM".into(),
            width: 2,
            height: 2,
            srgb: false,
            pixels: [255, 90, 210, 255].repeat(4),
            generation: 1,
        });
        let em_id = scene.add_texture(TextureData {
            id: TextureId(0),
            name: "NeonEmissive".into(),
            width: 2,
            height: 2,
            srgb: true,
            pixels: [10, 240, 255, 255].repeat(4),
            generation: 1,
        });

        let mut mat = PbrMaterial::default_clay(MaterialId(0), "TexturedMetal");
        mat.base_color = [0.9, 0.85, 0.8, 1.0];
        mat.albedo_texture = Some(alb_id);
        mat.normal_texture = Some(nrm_id);
        mat.metallic_roughness_texture = Some(mr_id);
        mat.emissive_texture = Some(em_id);
        let mid = scene.add_material(mat);
        scene.create_primitive_entity(
            "TexturedCube",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::IDENTITY,
            Some(mid),
            vec![],
        );

        let dir = std::env::temp_dir().join("bary_usd_uvtex_test");
        let _ = std::fs::remove_dir_all(&dir);
        let usda_path = dir.join("scene.usda");
        export_usda(&scene, &usda_path).expect("export usda with UsdUVTexture");

        let usda_txt = std::fs::read_to_string(&usda_path).expect("read exported usda");
        assert!(usda_txt.contains("UsdPrimvarReader_float2"));
        assert!(usda_txt.contains("inputs:diffuseColor.connect"));
        assert!(usda_txt.contains("inputs:normal.connect"));
        assert!(usda_txt.contains("inputs:roughness.connect"));
        assert!(usda_txt.contains("inputs:emissiveColor.connect"));

        let mut restored = Scene::new_empty("UsdPbrTexRestored");
        let ids = import_usda(&mut restored, &usda_path).expect("import usda with textures");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(ids.len(), 1);
        let rmat_id = restored.entities[&ids[0]].material_id.expect("material bound");
        let rmat = &restored.materials[&rmat_id];
        assert!((rmat.base_color[0] - 0.9).abs() < 1e-3, "scalar fallback must not be clobbered by .connect");
        let r_alb = &restored.textures[&rmat.albedo_texture.expect("albedo texture restored")];
        assert_eq!((r_alb.width, r_alb.height, r_alb.srgb), (2, 2, true));
        assert_eq!(&r_alb.pixels[0..4], &[240, 40, 40, 255]);
        let r_nrm = &restored.textures[&rmat.normal_texture.expect("normal texture restored")];
        assert!(!r_nrm.srgb);
        let r_mr = &restored.textures[&rmat.metallic_roughness_texture.expect("MR texture restored")];
        assert_eq!((r_mr.pixels[1], r_mr.pixels[2], r_mr.srgb), (90, 210, false));
        let r_em = &restored.textures[&rmat.emissive_texture.expect("emissive texture restored")];
        assert_eq!((r_em.pixels[2], r_em.srgb), (255, true));
    }

    #[test]
    fn usda_point_instancer_bidirectional_roundtrip_and_multi_proto_import() {
        let mut scene = Scene::new_empty("UsdInstancedBolts");
        let bolt_mesh_id = scene.add_mesh(
            "HexBolt",
            PrimitiveSpec::Cube { size: [0.2, 0.5, 0.2] }.build(),
        );
        let mat_id = scene.materials.keys().next().copied();

        // Spawn 6 static entities sharing ONE MeshId + MaterialId
        for i in 0..6usize {
            let eid = scene.alloc_entity_id();
            let tf = Transform::from_euler_deg(
                Vec3::new(i as f32 * 1.5, 0.25, -2.0),
                Vec3::new(0.0, i as f32 * 30.0, 0.0),
                Vec3::new(1.0, 1.0 + i as f32 * 0.1, 1.0),
            );
            scene.entities.insert(
                eid,
                Entity {
                    id: eid,
                    name: format!("Bolt_{i}"),
                    parent: None,
                    transform: tf,
                    mesh_id: Some(bolt_mesh_id),
                    material_id: mat_id,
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
        }

        let usda = export_usda_string(&scene);
        assert!(usda.contains("def Scope \"Prototypes\""));
        assert!(usda.contains("def PointInstancer \"Instancer_HexBolt_"));
        assert_eq!(usda.matches("def Mesh \"").count(), 1, "mesh geometry must be emitted ONCE");

        let mut restored = Scene::new_empty("UsdInstancedRestored");
        let ids = import_usda_str(&mut restored, &usda).expect("import PointInstancer usda");
        assert_eq!(ids.len(), 6, "prototype mesh must NOT spawn an extra standalone entity");
        assert_eq!(restored.meshes.len(), 1, "all 6 instances must share ONE MeshId");
        let shared_mid = restored.entities[&ids[0]].mesh_id.unwrap();
        for (i, &eid) in ids.iter().enumerate() {
            let ent = &restored.entities[&eid];
            assert_eq!(ent.mesh_id, Some(shared_mid));
            assert!((ent.transform.translation.x - i as f32 * 1.5).abs() < 1e-3);
            assert!((ent.transform.translation.z - (-2.0)).abs() < 1e-3);
            assert!((ent.transform.scale.y - (1.0 + i as f32 * 0.1)).abs() < 1e-3);
            let expected_q = Quat::from_rotation_y((i as f32 * 30.0).to_radians());
            let q_dot = ent.transform.rotation.dot(expected_q).abs();
            assert!(q_dot > 0.9999, "expected rotation {} deg, dot={q_dot}", i * 30);
        }

        // External Pixar/Houdini multi-prototype PointInstancer with parent transform & out-of-bounds index guard
        let multi_usda = r#"#usda 1.0
def Xform "World" {
    def Scope "Prototypes" {
        def Mesh "ProtoA" {
            int[] faceVertexCounts = [3]
            int[] faceVertexIndices = [0, 1, 2]
            point3f[] points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        }
        def Mesh "ProtoB" {
            int[] faceVertexCounts = [3]
            int[] faceVertexIndices = [0, 1, 2]
            point3f[] points = [(0, 0, 0), (0, 0, 2), (0, 2, 0)]
        }
    }
    def PointInstancer "CityScatter" {
        double3 xformOp:translate = (10, 0, -5)
        rel prototypes = [</World/Prototypes/ProtoA>, </World/Prototypes/ProtoB>]
        int[] protoIndices = [0, 1, 0, 99]
        point3f[] positions = [(1, 2, 3), (4, 0, 5), (-2, 1, 0), (0, 0, 0)]
        quatf[] orientations = [(1, 0, 0, 0), (0.707107, 0, 0.707107, 0), (1, 0, 0, 0), (1, 0, 0, 0)]
    }
}
"#;
        let mut ext = Scene::new_empty("UsdMultiProto");
        let ext_ids = import_usda_str(&mut ext, multi_usda).expect("import multi-proto PointInstancer");
        assert_eq!(ext_ids.len(), 3, "out-of-bounds protoIndex 99 must be skipped safely");
        assert_eq!(ext.meshes.len(), 2);
        assert_eq!(ext.entities[&ext_ids[0]].mesh_id, ext.entities[&ext_ids[2]].mesh_id);
        assert_ne!(ext.entities[&ext_ids[0]].mesh_id, ext.entities[&ext_ids[1]].mesh_id);
        assert!((ext.entities[&ext_ids[0]].transform.translation.x - 11.0).abs() < 1e-3);
        assert!((ext.entities[&ext_ids[1]].transform.translation.z - 0.0).abs() < 1e-3);
        assert!((ext.entities[&ext_ids[1]].transform.euler_deg().y - 90.0).abs() < 0.25);
    }

    #[test]
    fn usda_camera_dof_focus_distance_and_fstop_roundtrip() {
        let mut scene = Scene::new_empty("UsdDofCam");
        {
            let cam = scene.active_camera_mut();
            cam.fov_y_deg = 36.0;
            cam.dof_focus_distance = 4.25;
            let focal_mm = 12.0 / (18.0f32.to_radians()).tan();
            cam.dof_aperture = bary_scene::Camera::f_stop_to_aperture_radius(2.8, focal_mm);
        }
        let usda = export_usda_string(&scene);
        assert!(usda.contains("float focusDistance = 4.2500"), "missing focusDistance in {usda}");
        assert!(usda.contains("float fStop = 2.8000"), "missing fStop in {usda}");

        let mut restored = Scene::new_empty("UsdDofRestored");
        import_usda_str(&mut restored, &usda).expect("import USD DoF camera");
        let rcam = restored.active_camera();
        assert!((rcam.dof_focus_distance - 4.25).abs() < 1e-3);
        assert!((rcam.dof_aperture - scene.active_camera().dof_aperture).abs() < 1e-4);
    }

    #[test]
    fn usda_physical_light_units_and_alpha_blend_texture_vs_glass_roundtrip() {
        let mut scene = Scene::new_empty("UsdRadiometryAndAlpha");
        scene.lights.clear();

        // 1. Physical lights: 1000 W 2x2m RectArea (~79.58 W/(sr·m²)), 6830 cd Point (= 10 W/sr), 6830 lx Sun (= 10 W/m²)
        let mut rect = Light::rect_area(
            bary_scene::LightId(1),
            "KeyWatts",
            Vec3::new(0.0, 4.0, 2.0),
            Vec3::ZERO,
            [2.0, 2.0],
            [1.0, 1.0, 1.0],
            1000.0,
            false,
        );
        rect.unit = bary_scene::LightUnit::Watts;
        scene.lights.insert(rect.id, rect);

        let mut pt = Light::point(
            bary_scene::LightId(2),
            "FillCandela",
            Vec3::new(2.0, 2.0, 2.0),
            [1.0, 0.9, 0.8],
            6830.0,
            20.0,
        );
        pt.unit = bary_scene::LightUnit::Candela;
        scene.lights.insert(pt.id, pt);

        let mut sun = Light::directional(
            bary_scene::LightId(3),
            "SunLux",
            Vec3::new(-0.4, -0.8, -0.4),
            [1.0, 0.98, 0.92],
            6830.0,
        );
        sun.unit = bary_scene::LightUnit::Lux;
        scene.lights.insert(sun.id, sun);

        // 2. Materials: textured AlphaMode::Mask foliage, AlphaMode::Blend translucent decal (unlit), and clear dielectric glass
        let tex_id = scene.add_texture(TextureData::solid_color(
            TextureId(0),
            "LeafCutout",
            [60, 180, 70, 200],
            true,
        ));
        let mut leaf = PbrMaterial::default_clay(MaterialId(0), "LeafMask");
        leaf.alpha_mode = AlphaMode::Mask;
        leaf.alpha_cutoff = 0.45;
        leaf.albedo_texture = Some(tex_id);
        scene.add_material(leaf);

        let mut decal = PbrMaterial::default_clay(MaterialId(0), "StickerBlend");
        decal.base_color = [0.9, 0.2, 0.2, 0.35];
        decal.alpha_mode = AlphaMode::Blend;
        decal.unlit = true;
        scene.add_material(decal);

        let mut glass = PbrMaterial::default_clay(MaterialId(0), "CrystalGlass");
        glass.transmission = 0.92;
        glass.ior = 1.52;
        glass.roughness = 0.03;
        scene.add_material(glass);

        let mut jade = PbrMaterial::default_clay(MaterialId(0), "ImperialJade");
        jade.subsurface = 0.8;
        jade.subsurface_color = [0.25, 0.85, 0.45];
        jade.subsurface_radius = [0.35, 1.0, 0.4];
        scene.add_material(jade);

        let usda = export_usda_string(&scene);
        // Textured Mask wires DiffuseTex.outputs:a -> inputs:opacity.connect
        assert!(usda.contains("float inputs:opacity.connect = </World/Materials/LeafMask_"));
        assert!(usda.contains("DiffuseTex.outputs:a>"));
        assert!(usda.contains("float outputs:a"));

        let mut restored = Scene::new_empty("UsdRadiometryRestored");
        restored.lights.clear();
        import_usda_str(&mut restored, &usda).expect("import radiometry + alpha usda");

        let r_rect = restored.lights.values().find(|l| l.kind == LightKind::RectArea).unwrap();
        let expected_rect = 1000.0 / (std::f32::consts::PI * 4.0);
        assert!(
            (r_rect.intensity - expected_rect).abs() < 0.05,
            "expected radiometric ~{expected_rect:.2}, got {}",
            r_rect.intensity
        );
        let r_pt = restored.lights.values().find(|l| l.kind == LightKind::Point).unwrap();
        assert!((r_pt.intensity - 10.0).abs() < 0.05, "6830 cd -> 10 W/sr, got {}", r_pt.intensity);
        let r_sun = restored.lights.values().find(|l| l.kind == LightKind::Directional).unwrap();
        assert!((r_sun.intensity - 10.0).abs() < 0.05, "6830 lx -> 10 W/m², got {}", r_sun.intensity);

        let r_decal = restored.materials.values().find(|m| m.name.starts_with("StickerBlend")).unwrap();
        assert_eq!(r_decal.alpha_mode, AlphaMode::Blend);
        assert!((r_decal.base_color[3] - 0.35).abs() < 1e-3);
        assert!(r_decal.transmission < 1e-4, "AlphaMode::Blend must not be corrupted into glass");
        assert!(r_decal.unlit);

        let r_glass = restored.materials.values().find(|m| m.name.starts_with("CrystalGlass")).unwrap();
        assert_eq!(r_glass.alpha_mode, AlphaMode::Opaque);
        assert!((r_glass.transmission - 0.92).abs() < 1e-3);

        let r_jade = restored.materials.values().find(|m| m.name.starts_with("ImperialJade")).unwrap();
        assert!((r_jade.subsurface - 0.8).abs() < 1e-3);
        assert!((r_jade.subsurface_color[1] - 0.85).abs() < 1e-3);
        assert!((r_jade.subsurface_radius[0] - 0.35).abs() < 1e-3);
    }
}
