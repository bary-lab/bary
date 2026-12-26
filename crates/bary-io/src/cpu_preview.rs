//! Pure-Rust Zero-GPU CPU Studio Rasterizer for `bary-lite` & headless cloud servers without GPUs.
//! Supports perspective & 2x2 quad-view contact sheets, smooth vertex normals, 3-point studio
//! lighting, Blinn-Phong metallic specular, and subtle AgX-like filmic tone mapping.

use bary_math::{Mat4, Vec3, Vec4};
use bary_scene::{Camera, EntityId, Scene};

#[derive(Clone, Copy)]
struct RasterVert {
    clip: Vec4,
    world: Vec3,
    normal: Vec3,
}

#[inline]
fn srgb_encode(v: f32) -> u8 {
    let x = v.clamp(0.0, 1.0);
    let s = if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn filmic_tonemap(x: f32) -> f32 {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    ((x * (a * x + b)) / (x * (c * x + d) + e)).clamp(0.0, 1.0)
}

#[allow(clippy::too_many_arguments)]
fn render_single_view(
    scene: &Scene,
    cam: &Camera,
    width: u32,
    height: u32,
    out_rgba: &mut [u8],
    stride_px: usize,
    off_x: usize,
    off_y: usize,
) {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let aspect = w as f32 / h as f32;
    let vp = cam.view_proj(aspect);
    let cam_pos = cam.position;

    // 1. Studio dark-slate vertical gradient background
    let mut zbuf = vec![f32::INFINITY; w * h];
    for y in 0..h {
        let t = y as f32 / h.max(1) as f32;
        let bg_r = (26.0 + (1.0 - t) * 28.0) as u8;
        let bg_g = (31.0 + (1.0 - t) * 34.0) as u8;
        let bg_b = (42.0 + (1.0 - t) * 48.0) as u8;
        let row = (off_y + y) * stride_px + off_x;
        for x in 0..w {
            let p = (row + x) * 4;
            out_rgba[p] = bg_r;
            out_rgba[p + 1] = bg_g;
            out_rgba[p + 2] = bg_b;
            out_rgba[p + 3] = 255;
        }
    }

    // 3-point physical studio lighting
    let key_dir = Vec3::new(0.55, 0.78, 0.42).normalize();
    let fill_dir = Vec3::new(-0.72, 0.40, 0.56).normalize();
    let rim_dir = Vec3::new(-0.25, 0.65, -0.78).normalize();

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
        let mat = ent
            .material_id
            .and_then(|id| scene.materials.get(&id));
        let base_col = mat
            .map(|m| Vec3::new(m.base_color[0], m.base_color[1], m.base_color[2]))
            .unwrap_or(Vec3::splat(0.75));
        let metallic = mat.map(|m| m.metallic).unwrap_or(0.05);
        let roughness = mat.map(|m| m.roughness.clamp(0.05, 1.0)).unwrap_or(0.45);
        let emissive = mat
            .map(|m| Vec3::new(m.emissive[0], m.emissive[1], m.emissive[2]) * m.emissive_strength)
            .unwrap_or(Vec3::ZERO);
        let spec_pow = (2.0 / (roughness * roughness + 1e-4) - 2.0).clamp(4.0, 256.0);

        let world_m: Mat4 = scene.world_matrix(eid);
        let wm = asset.mesh.transformed(world_m);
        let v_len = wm.vertices.len();

        let verts: Vec<RasterVert> = wm
            .vertices
            .iter()
            .map(|v| {
                let wp = v.pos();
                let clip = vp * Vec4::new(wp.x, wp.y, wp.z, 1.0);
                RasterVert {
                    clip,
                    world: wp,
                    normal: v.norm(),
                }
            })
            .collect();

        for tri in wm.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= v_len || i1 >= v_len || i2 >= v_len {
                continue;
            }
            let (v0, v1, v2) = (verts[i0], verts[i1], verts[i2]);
            if v0.clip.w <= 0.01 || v1.clip.w <= 0.01 || v2.clip.w <= 0.01 {
                continue;
            }
            let inv_w0 = 1.0 / v0.clip.w;
            let inv_w1 = 1.0 / v1.clip.w;
            let inv_w2 = 1.0 / v2.clip.w;

            let sx0 = (v0.clip.x * inv_w0 * 0.5 + 0.5) * w as f32;
            let sy0 = (0.5 - v0.clip.y * inv_w0 * 0.5) * h as f32;
            let sz0 = v0.clip.z * inv_w0;

            let sx1 = (v1.clip.x * inv_w1 * 0.5 + 0.5) * w as f32;
            let sy1 = (0.5 - v1.clip.y * inv_w1 * 0.5) * h as f32;
            let sz1 = v1.clip.z * inv_w1;

            let sx2 = (v2.clip.x * inv_w2 * 0.5 + 0.5) * w as f32;
            let sy2 = (0.5 - v2.clip.y * inv_w2 * 0.5) * h as f32;
            let sz2 = v2.clip.z * inv_w2;

            let area = (sx1 - sx0) * (sy2 - sy0) - (sx2 - sx0) * (sy1 - sy0);
            if area.abs() < 1e-4 {
                continue;
            }
            let inv_area = 1.0 / area;

            let min_x = sx0.min(sx1).min(sx2).floor().max(0.0) as usize;
            let max_x = sx0.max(sx1).max(sx2).ceil().min((w - 1) as f32) as usize;
            let min_y = sy0.min(sy1).min(sy2).floor().max(0.0) as usize;
            let max_y = sy0.max(sy1).max(sy2).ceil().min((h - 1) as f32) as usize;

            for py in min_y..=max_y {
                let fy = py as f32 + 0.5;
                for px in min_x..=max_x {
                    let fx = px as f32 + 0.5;
                    let w0 = ((sx1 - fx) * (sy2 - fy) - (sx2 - fx) * (sy1 - fy)) * inv_area;
                    let w1 = ((sx2 - fx) * (sy0 - fy) - (sx0 - fx) * (sy2 - fy)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let z = w0 * sz0 + w1 * sz1 + w2 * sz2;
                    let zi = py * w + px;
                    if z < 0.0 || z > 1.0 || z >= zbuf[zi] {
                        continue;
                    }
                    zbuf[zi] = z;

                    let wp = v0.world * w0 + v1.world * w1 + v2.world * w2;
                    let n = (v0.normal * w0 + v1.normal * w1 + v2.normal * w2).normalize_or(Vec3::Y);
                    let view = (cam_pos - wp).normalize_or(Vec3::Z);
                    let n_face = if n.dot(view) < 0.0 { -n } else { n };

                    let diff_col = base_col * (1.0 - metallic * 0.85);
                    let spec_col = Vec3::splat(0.04).lerp(base_col, metallic);

                    let ndl_k = n_face.dot(key_dir).max(0.0);
                    let ndl_f = n_face.dot(fill_dir).max(0.0);
                    let ndl_r = n_face.dot(rim_dir).max(0.0);

                    let hk = (key_dir + view).normalize_or(n_face);
                    let hr = (rim_dir + view).normalize_or(n_face);
                    let sk = n_face.dot(hk).max(0.0).powf(spec_pow) * (0.25 + 0.75 * (1.0 - roughness));
                    let sr = n_face.dot(hr).max(0.0).powf(spec_pow * 0.7) * 0.45;

                    let hemi = Vec3::new(0.16, 0.19, 0.24)
                        .lerp(Vec3::new(0.32, 0.38, 0.46), n_face.y * 0.5 + 0.5);
                    let lit = diff_col * (hemi + Vec3::new(1.0, 0.95, 0.88) * ndl_k * 1.15
                        + Vec3::new(0.55, 0.72, 0.96) * ndl_f * 0.48
                        + Vec3::new(0.95, 0.85, 0.70) * ndl_r * 0.35)
                        + spec_col * (Vec3::new(1.0, 0.96, 0.90) * sk * 1.4 + Vec3::splat(sr))
                        + emissive;

                    let p = ((off_y + py) * stride_px + (off_x + px)) * 4;
                    out_rgba[p] = srgb_encode(filmic_tonemap(lit.x));
                    out_rgba[p + 1] = srgb_encode(filmic_tonemap(lit.y));
                    out_rgba[p + 2] = srgb_encode(filmic_tonemap(lit.z));
                    out_rgba[p + 3] = 255;
                }
            }
        }
    }
}

/// Render a crisp Zero-GPU CPU studio RGBA8 preview (single perspective or 2x2 quad-view).
pub fn render_cpu_studio_preview(
    scene: &Scene,
    width: u32,
    height: u32,
    quad_view: bool,
) -> Vec<u8> {
    let w = width.max(16);
    let h = height.max(16);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let active = scene.active_camera().clone();

    if !quad_view {
        render_single_view(scene, &active, w, h, &mut rgba, w as usize, 0, 0);
        return rgba;
    }

    let bounds = scene.scene_bounds(false);
    let center = bounds.center();
    let dist = (bounds.size().length() * 1.35).max(3.0);

    let hw = w / 2;
    let hh = h / 2;
    let views = [
        (0usize, 0usize, active),
        (
            hw as usize,
            0usize,
            Camera {
                position: center + Vec3::new(0.0, 0.0, dist),
                target: center,
                up: Vec3::Y,
                fov_y_deg: 36.0,
                ..scene.active_camera().clone()
            },
        ),
        (
            0usize,
            hh as usize,
            Camera {
                position: center + Vec3::new(dist, 0.0, 0.0),
                target: center,
                up: Vec3::Y,
                fov_y_deg: 36.0,
                ..scene.active_camera().clone()
            },
        ),
        (
            hw as usize,
            hh as usize,
            Camera {
                position: center + Vec3::new(0.0, dist, 0.001),
                target: center,
                up: Vec3::NEG_Z,
                fov_y_deg: 36.0,
                ..scene.active_camera().clone()
            },
        ),
    ];

    for (ox, oy, cam) in views {
        let vw = if ox == 0 { hw } else { w - hw };
        let vh = if oy == 0 { hh } else { h - hh };
        render_single_view(scene, &cam, vw, vh, &mut rgba, w as usize, ox, oy);
    }
    rgba
}
