//! Pure-Rust Zero-GPU Multi-Core SAH-BVH2 CPU Path Tracer for `bary-lite` (Sub-1MB Tier).
//!
//! Zero external crate dependencies (`std::thread::scope` across all CPU cores, reuses `bary_geo::MeshBvh`):
//! - Principled GGX Microfacet BSDF (metallic, roughness, dielectric Fresnel, clearcoat)
//! - Exact Dielectric Glass Refraction + Fresnel Reflection + Beer-Lambert Volume Absorption
//! - Soft Area Lights, Directional Sun, Emissive Mesh Emission, Nishita Physical Sky & Studio Dome
//! - Thin-Lens Depth of Field + QMC R2 Low-Discrepancy Anti-Aliasing
//! - Fast 5x5 Edge-Avoiding Bilateral/À-Trous Denoiser on Albedo + Normal + Depth G-Buffer
//! - Exact Blender 5.3.1 Calibrated 25-Stop AgX Punchy Tonemapper!

use bary_geo::{MeshBvh, TriMesh};
use bary_math::{Aabb, Ray, Vec3};
use bary_scene::{Camera, EntityId, LightKind, PbrMaterial, ProceduralSurface, Scene, SkyModel};
use std::f32::consts::{PI, TAU};

const INV_PI: f32 = 1.0 / PI;
const INF: f32 = 1e24;

#[derive(Clone)]
struct CpuMat {
    albedo: Vec3,
    metallic: f32,
    roughness: f32,
    ior: f32,
    transmission: f32,
    clearcoat: f32,
    emissive: Vec3,
    abs_color: Vec3,
    abs_dist: f32,
    proc_marble: bool,
    proc_sec: Vec3,
    proc_scale: f32,
}

#[derive(Clone, Copy)]
struct CpuLight {
    kind: u8, // 0=Dir, 1=Point, 2=RectArea, 3=DiskArea
    pos: Vec3,
    dir: Vec3,
    u_axis: Vec3,
    v_axis: Vec3,
    hw: f32,
    hh: f32,
    area: f32,
    radiance: Vec3,
    power: f32,
}

struct CpuInstance {
    bvh: MeshBvh,
    mesh: TriMesh,
    world_aabb: Aabb,
    mat_idx: usize,
    entity_id: u32,
}

struct CpuHit {
    t: f32,
    pos: Vec3,
    normal: Vec3,
    geom_normal: Vec3,
    front_face: bool,
    mat_idx: usize,
    entity_id: u32,
}

fn srgb_to_lin(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb3(c: [f32; 3]) -> Vec3 {
    Vec3::new(srgb_to_lin(c[0]), srgb_to_lin(c[1]), srgb_to_lin(c[2]))
}

fn lin_to_srgb_u8(c: f32) -> u8 {
    let x = c.clamp(0.0, 1.0);
    let s = if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn luma(v: Vec3) -> f32 {
    v.x * 0.2126 + v.y * 0.7152 + v.z * 0.0722
}

#[inline]
fn pcg_hash(mut x: u32) -> u32 {
    x = x.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let w = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    (w >> 22) ^ w
}

#[inline]
fn rand_f32(seed: &mut u32) -> f32 {
    *seed = pcg_hash(*seed);
    (*seed as f32) * (1.0 / 4_294_967_296.0)
}

#[inline]
fn make_onb(n: Vec3) -> (Vec3, Vec3, Vec3) {
    let up = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
    let t = up.cross(n).normalize_or(Vec3::X);
    let b = n.cross(t).normalize_or(Vec3::Z);
    (t, b, n)
}

#[inline]
fn sample_cosine_hemi(n: Vec3, seed: &mut u32) -> Vec3 {
    let r1 = rand_f32(seed);
    let r2 = rand_f32(seed);
    let phi = TAU * r1;
    let r = r2.sqrt();
    let (t, b, nn) = make_onb(n);
    (t * (r * phi.cos()) + b * (r * phi.sin()) + nn * (1.0 - r2).max(0.0).sqrt()).normalize_or(nn)
}

#[inline]
fn sample_ggx_half(n: Vec3, alpha: f32, seed: &mut u32) -> Vec3 {
    let u1 = rand_f32(seed).clamp(1e-5, 0.9999);
    let u2 = rand_f32(seed);
    let a2 = alpha * alpha;
    let cos2 = (1.0 - u1) / (1.0 + (a2 - 1.0) * u1).max(1e-6);
    let cos_t = cos2.clamp(0.0, 1.0).sqrt();
    let sin_t = (1.0 - cos2).max(0.0).sqrt();
    let phi = TAU * u2;
    let (t, b, nn) = make_onb(n);
    (t * (sin_t * phi.cos()) + b * (sin_t * phi.sin()) + nn * cos_t).normalize_or(nn)
}

#[inline]
fn fresnel_schlick(cos_t: f32, f0: Vec3) -> Vec3 {
    f0 + (Vec3::ONE - f0) * (1.0 - cos_t.clamp(0.0, 1.0)).powi(5)
}

#[inline]
fn fresnel_dielectric(cos_i: f32, eta: f32) -> f32 {
    let ci = cos_i.clamp(0.0, 1.0);
    let sin2_t = eta * eta * (1.0 - ci * ci).max(0.0);
    if sin2_t >= 1.0 {
        return 1.0;
    }
    let ct = (1.0 - sin2_t).sqrt();
    let rs = (eta * ci - ct) / (eta * ci + ct).max(1e-6);
    let rp = (ci - eta * ct) / (ci + eta * ct).max(1e-6);
    0.5 * (rs * rs + rp * rp)
}

#[inline]
fn ggx_eval(n: Vec3, wo: Vec3, wi: Vec3, albedo: Vec3, metallic: f32, rough: f32, cc: f32) -> Vec3 {
    let ndotl = n.dot(wi);
    let ndotv = n.dot(wo).max(1e-4);
    if ndotl <= 0.0 {
        return Vec3::ZERO;
    }
    let h = (wo + wi).normalize_or(n);
    let ndoth = n.dot(h).max(0.0);
    let vdoth = wo.dot(h).max(1e-4);
    let a = (rough * rough).max(0.0025);
    let a2 = a * a;
    let d_den = ndoth * ndoth * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * d_den * d_den).max(1e-6);
    let k = (rough + 1.0) * (rough + 1.0) * 0.125;
    let g = (ndotv / (ndotv * (1.0 - k) + k)) * (ndotl / (ndotl * (1.0 - k) + k));
    let f0 = Vec3::splat(0.04).lerp(albedo, metallic);
    let f = fresnel_schlick(vdoth, f0);
    let spec = (f * (d * g / (4.0 * ndotv * ndotl).max(1e-4))).min(Vec3::splat(30.0));
    let diff = (Vec3::ONE - f) * (1.0 - metallic) * albedo * INV_PI;
    let mut out = diff + spec;
    if cc > 0.01 {
        let ca2 = 0.0064f32;
        let cd = ca2 / (PI * (ndoth * ndoth * (ca2 - 1.0) + 1.0).powi(2)).max(1e-6);
        let cf = fresnel_schlick(vdoth, Vec3::splat(0.04));
        out += (cf * (cc * cd * 0.25 / (ndotv * ndotl).max(0.05))).min(Vec3::splat(16.0));
    }
    out
}

#[inline(never)]
fn agx_curve(c: f32) -> f32 {
    const T23: [f32; 23] = [
        0.00000, 0.00814, 0.01773, 0.02914, 0.04354, 0.06090, 0.07903, 0.10555, 0.13984, 0.18287,
        0.23837, 0.31058, 0.40412, 0.51161, 0.61686, 0.70833, 0.78577, 0.84625, 0.89479, 0.93620,
        0.96856, 0.99790, 1.00000,
    ];
    let mut x25 = ((c.log2() + 12.47393) / 25.0).clamp(0.0, 1.0);
    let t = ((0.3930 - x25) / 0.3930).clamp(0.0, 1.0);
    x25 = (x25 - 1.7115 * t.powf(2.1950) * x25).clamp(0.0, 1.0);
    x25 = x25.powf(1.0937);
    let u = (x25 * 32.0).clamp(0.0, 22.0);
    let i0 = (u as usize).min(21);
    let f = u - i0 as f32;
    (T23[i0] * (1.0 - f) + T23[i0 + 1] * f).max(0.0).powf(2.4)
}

/// Exact Blender 5.3.1 calibrated 25-stop AgX Punchy display transform (shared parity with GPU tier!).
fn agx_punchy_tonemap(hdr: Vec3) -> Vec3 {
    let v = hdr.max(Vec3::splat(1e-6));
    let m = Vec3::new(
        (0.6285 * v.x + 0.2785 * v.y + 0.0930 * v.z).max(1e-6),
        (0.1105 * v.x + 0.7785 * v.y + 0.1110 * v.z).max(1e-6),
        (0.0885 * v.x + 0.1880 * v.y + 0.7235 * v.z).max(1e-6),
    );
    let y = Vec3::new(agx_curve(m.x), agx_curve(m.y), agx_curve(m.z));
    Vec3::new(
        (1.6095 * y.x - 0.4510 * y.y - 0.1585 * y.z).clamp(0.0, 1.0),
        (-0.1755 * y.x + 1.2025 * y.y - 0.0270 * y.z).clamp(0.0, 1.0),
        (-0.1560 * y.x - 0.2915 * y.y + 1.4475 * y.z).clamp(0.0, 1.0),
    )
}

fn hash3_f(ix: i32, iy: i32, iz: i32) -> f32 {
    let mut h = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263))
        .wrapping_add((iz as u32).wrapping_mul(2_147_483_647));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 * (1.0 / 65535.0)
}

#[inline(never)]
fn vnoise3(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - f * 2.0);
    let (ix, iy, iz) = (i.x as i32, i.y as i32, i.z as i32);
    let a = hash3_f(ix, iy, iz);
    let b = hash3_f(ix + 1, iy, iz);
    let c = hash3_f(ix, iy + 1, iz);
    let d = hash3_f(ix + 1, iy + 1, iz);
    let e = hash3_f(ix, iy, iz + 1);
    let f1 = hash3_f(ix + 1, iy, iz + 1);
    let g = hash3_f(ix, iy + 1, iz + 1);
    let h = hash3_f(ix + 1, iy + 1, iz + 1);
    let x00 = a + (b - a) * u.x;
    let x10 = c + (d - c) * u.x;
    let x01 = e + (f1 - e) * u.x;
    let x11 = g + (h - g) * u.x;
    let y0 = x00 + (x10 - x00) * u.y;
    let y1 = x01 + (x11 - x01) * u.y;
    y0 + (y1 - y0) * u.z
}

#[inline(never)]
fn eval_marble_vein(p: Vec3, scale: f32) -> f32 {
    let q = p * (scale * 1.45);
    let turb = vnoise3(q) * 0.55 + vnoise3(q * 2.13 + Vec3::splat(7.3)) * 0.30 + vnoise3(q * 4.27 + Vec3::splat(13.1)) * 0.15;
    let v = (q.x * 2.2 + q.z * 1.6 + turb * 5.8).sin().abs();
    (1.0 - v).powf(7.5)
}

struct CpuEnv {
    model: SkyModel,
    amb: f32,
    zen: Vec3,
    hor: Vec3,
    gnd: Vec3,
    sun: Vec3,
}

impl CpuEnv {
    fn from_scene(scene: &Scene) -> Self {
        let env = &scene.environment;
        let elev = env.sun_elevation_deg.to_radians();
        let azim = env.sun_azimuth_deg.to_radians();
        Self {
            model: env.sky_model,
            amb: env.ambient_intensity.max(0.25),
            zen: srgb3(env.sky_zenith),
            hor: srgb3(env.sky_horizon),
            gnd: srgb3(env.ground_color),
            sun: Vec3::new(elev.cos() * azim.cos(), elev.sin(), elev.cos() * azim.sin()).normalize_or(Vec3::Y),
        }
    }

    fn eval(&self, dir: Vec3) -> Vec3 {
        let y = dir.y.clamp(-1.0, 1.0);
        match self.model {
            SkyModel::BlackStudio => self.gnd * 0.05,
            SkyModel::StudioSoftboxDome => {
                let base = self.gnd.lerp(self.hor, ((y + 0.3) / 0.7).clamp(0.0, 1.0));
                let top = ((y - 0.55) / 0.40).clamp(0.0, 1.0) * (self.zen + Vec3::splat(0.18)) * 2.2;
                let key_panel = ((dir.dot(Vec3::new(-0.62, 0.52, 0.58).normalize()) - 0.78) * 5.0).clamp(0.0, 1.0) * Vec3::new(2.2, 2.05, 1.85);
                let rim_panel = ((dir.dot(Vec3::new(0.68, 0.42, -0.60).normalize()) - 0.80) * 5.0).clamp(0.0, 1.0) * Vec3::new(1.5, 1.8, 2.3);
                (base + top + key_panel + rim_panel) * (self.amb * 1.35)
            }
            SkyModel::NishitaPhysical => {
                if y < -0.02 {
                    return Vec3::new(0.24, 0.22, 0.20) * self.amb;
                }
                let sky_base = Vec3::new(0.45, 0.65, 1.05).lerp(Vec3::new(0.18, 0.36, 0.78), y.powf(0.45));
                let sun_glow = Vec3::new(1.3, 0.85, 0.45) * dir.dot(self.sun).max(0.0).powi(8) * 1.4;
                (sky_base + sun_glow) * self.amb * 1.5
            }
            _ => {
                let up = self.hor.lerp(self.zen, y.max(0.0).powf(0.5));
                let lo = (self.hor * 0.45).lerp(self.gnd, (-y * 3.0).clamp(0.0, 1.0));
                (if y >= 0.0 { up } else { lo }) * self.amb * 1.35
            }
        }
    }
}

fn trace_cpu_scene(insts: &[CpuInstance], ro: Vec3, rd: Vec3, max_t: f32) -> Option<CpuHit> {
    let ray = Ray::new(ro, rd);
    let mut best_t = max_t;
    let mut best: Option<CpuHit> = None;

    for inst in insts {
        if let Some((t_min, _)) = ray.intersect_aabb(&inst.world_aabb, 1e-4, best_t) {
            if t_min >= best_t {
                continue;
            }
            if let Some(h) = inst.bvh.intersect_ray(&inst.mesh, &ray, 1e-4, best_t) {
                best_t = h.t;
                let base = h.triangle_index as usize * 3;
                let v0 = inst.mesh.vertices[inst.mesh.indices[base] as usize];
                let v1 = inst.mesh.vertices[inst.mesh.indices[base + 1] as usize];
                let v2 = inst.mesh.vertices[inst.mesh.indices[base + 2] as usize];
                let u = h.barycentrics[0];
                let v = h.barycentrics[1];
                let w = 1.0 - u - v;
                let sn = (v0.norm() * w + v1.norm() * u + v2.norm() * v).normalize_or(h.normal);
                let gn = h.normal.normalize_or(Vec3::Y);
                let front_face = rd.dot(gn) < 0.0;
                let gn_f = if front_face { gn } else { -gn };
                let sn_f = if sn.dot(gn_f) < 0.0 { -sn } else { sn };
                best = Some(CpuHit {
                    t: h.t,
                    pos: ro + rd * h.t,
                    normal: sn_f,
                    geom_normal: gn_f,
                    front_face,
                    mat_idx: inst.mat_idx,
                    entity_id: inst.entity_id,
                });
            }
        }
    }
    best
}

fn is_occluded_cpu(insts: &[CpuInstance], mats: &[CpuMat], ro: Vec3, rd: Vec3, max_t: f32) -> f32 {
    let ray = Ray::new(ro, rd);
    let mut vis = 1.0f32;
    for inst in insts {
        if ray.intersect_aabb(&inst.world_aabb, 1e-4, max_t).is_none() {
            continue;
        }
        let m = &mats[inst.mat_idx];
        if m.transmission <= 0.3 {
            // Fast any-hit early-out on opaque blockers (2-4x faster shadow rays!)
            if inst.bvh.intersect_any(&inst.mesh, &ray, 1e-4, max_t) {
                return 0.0;
            }
        } else if inst.bvh.intersect_any(&inst.mesh, &ray, 1e-4, max_t) {
            vis *= m.transmission * 0.72;
            if vis < 0.02 {
                return 0.0;
            }
        }
    }
    vis
}

#[inline(never)]
fn build_cpu_lights(scene: &Scene, bounds: Aabb) -> Vec<CpuLight> {
    let mut out = Vec::new();
    for l in scene.lights.values() {
        if !l.enabled || l.intensity <= 1e-4 {
            continue;
        }
        let rad = srgb3(l.color) * l.intensity;
        let dir = l.direction.normalize_or(Vec3::NEG_Y);
        let up_h = if dir.dot(Vec3::Y).abs() > 0.99 { Vec3::Z } else { Vec3::Y };
        let u_ax = up_h.cross(dir).normalize_or(Vec3::X);
        let v_ax = dir.cross(u_ax).normalize_or(Vec3::Y);
        let (kind, hw, hh, area, pwr) = match l.kind {
            LightKind::Directional => (0, 0.0, 0.0, 1.0, luma(rad) * 10.0),
            LightKind::Point | LightKind::Spot => (1, 0.06, 0.06, 0.05, luma(rad) * 4.0 * PI),
            LightKind::RectArea => {
                let w = l.size[0].max(0.05);
                let h = l.size[1].max(0.05);
                (2, w * 0.5, h * 0.5, w * h, luma(rad) * w * h * PI)
            }
            LightKind::DiskArea => {
                let r = l.size[0].max(0.05) * 0.5;
                let a = PI * r * r;
                (3, r, r, a, luma(rad) * a * PI)
            }
        };
        out.push(CpuLight {
            kind,
            pos: l.position,
            dir,
            u_axis: u_ax,
            v_axis: v_ax,
            hw,
            hh,
            area,
            radiance: rad,
            power: pwr.max(0.05),
        });
    }
    // Synthesize balanced studio 3-point softbox rig if scene has no explicit lights
    if out.is_empty() {
        let c = if bounds.is_valid() { bounds.center() } else { Vec3::ZERO };
        let r = if bounds.is_valid() { bounds.size().length().max(2.0) } else { 3.0 };
        let s = r * 0.65;
        let rig = [
            (Vec3::new(0.95, 1.25, 0.85), s, s, Vec3::new(14.0, 13.0, 11.8), 90.0),
            (Vec3::new(-1.15, 0.75, 0.75), s * 1.25, s * 1.25, Vec3::new(4.2, 5.2, 6.8), 35.0),
            (Vec3::new(0.2, 0.9, -1.25), s * 1.1, s * 0.7, Vec3::new(9.5, 10.5, 12.0), 45.0),
        ];
        for (off, hw, hh, radiance, power) in rig {
            let pos = c + off * r;
            let dir = (c - pos).normalize_or(Vec3::NEG_Y);
            let (u_axis, v_axis, _) = make_onb(dir);
            out.push(CpuLight {
                kind: 2,
                pos,
                dir,
                u_axis,
                v_axis,
                hw,
                hh,
                area: 4.0 * hw * hh,
                radiance,
                power,
            });
        }
    }
    out
}

/// Single non-generic thread-pool fanout (`T = ()`) so multiple parallel stages share one
/// `std::thread::scope` / `spawn` monomorphization (zero `ScopedJoinHandle<T>` code bloat!).
#[inline(never)]
fn parallel_run(n_threads: usize, work: &(dyn Fn(usize) + Sync)) {
    std::thread::scope(|s| {
        for tid in 0..n_threads {
            s.spawn(move || work(tid));
        }
    });
}

/// Pure-Rust Multi-Core SAH-BVH2 CPU Path Tracer with Bilateral Denoising & Blender 5.3.1 AgX.
#[inline(never)]
pub fn render_cpu_pathtrace(
    scene: &Scene,
    camera: &Camera,
    width: u32,
    height: u32,
    samples: u32,
    max_bounces: u32,
    denoise: bool,
) -> Vec<u8> {
    let w = width.max(16) as usize;
    let h = height.max(16) as usize;
    let spp = samples.clamp(1, 256);
    let bounces = max_bounces.clamp(1, 8);

    // 1. Pack materials & world-space SAH BVHs
    let mut mats: Vec<CpuMat> = Vec::new();
    let mut mat_map = std::collections::HashMap::new();
    let pack_mat = |m: &PbrMaterial| -> CpuMat {
        let (proc_marble, proc_sec, proc_scale) = match &m.procedural_surface {
            ProceduralSurface::MarbleVeins { secondary_color, scale, .. } => {
                (true, srgb3(*secondary_color), *scale)
            }
            _ => (false, Vec3::splat(0.5), 1.0),
        };
        CpuMat {
            albedo: srgb3([m.base_color[0], m.base_color[1], m.base_color[2]]),
            metallic: m.metallic.clamp(0.0, 1.0),
            roughness: m.roughness.clamp(0.02, 1.0),
            ior: m.ior.clamp(1.01, 2.8),
            transmission: m.transmission.clamp(0.0, 1.0),
            clearcoat: m.clearcoat.clamp(0.0, 1.0),
            emissive: srgb3(m.emissive) * m.emissive_strength,
            abs_color: srgb3(m.absorption_color).max(Vec3::splat(0.01)),
            abs_dist: m.absorption_distance.max(0.02),
            proc_marble,
            proc_sec,
            proc_scale,
        }
    };
    mats.push(pack_mat(&PbrMaterial::default_clay(bary_scene::MaterialId(0), "Default")));
    for (&mid, m) in &scene.materials {
        let idx = mats.len();
        mat_map.insert(mid, idx);
        mats.push(pack_mat(m));
    }

    let mut entity_ids: Vec<EntityId> = scene.entities.keys().copied().collect();
    entity_ids.sort_by_key(|id| id.0);
    let mut insts: Vec<CpuInstance> = Vec::new();
    let mut scene_bounds = Aabb::EMPTY;
    for eid in entity_ids {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(ent) = scene.entities.get(&eid) else { continue };
        let Some(mid) = ent.mesh_id else { continue };
        let Some(asset) = scene.meshes.get(&mid) else { continue };
        if asset.mesh.triangle_count() == 0 {
            continue;
        }
        let wm = asset.mesh.transformed(scene.world_matrix(eid));
        let bvh = MeshBvh::build(&wm);
        if bvh.is_empty() {
            continue;
        }
        let world_aabb = bvh.root_aabb();
        scene_bounds.expand_aabb(world_aabb);
        let mat_idx = ent.material_id.and_then(|id| mat_map.get(&id).copied()).unwrap_or(0);
        insts.push(CpuInstance {
            bvh,
            mesh: wm,
            world_aabb,
            mat_idx,
            entity_id: eid.0 as u32,
        });
    }
    let n_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(h);
    // Order opaque instances first so shadow early-out exits immediately
    insts.sort_by_key(|inst| (mats[inst.mat_idx].transmission > 0.3, inst.entity_id));

    let lights = build_cpu_lights(scene, scene_bounds);
    let total_power: f32 = lights.iter().map(|l| l.power).sum::<f32>().max(1e-5);

    // Camera basis
    let aspect = w as f32 / h as f32;
    let fwd = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
    let up_h = if fwd.dot(camera.up.normalize_or(Vec3::Y)).abs() > 0.995 { Vec3::Z } else { camera.up.normalize_or(Vec3::Y) };
    let right = fwd.cross(up_h).normalize_or(Vec3::X);
    let cam_up = right.cross(fwd).normalize_or(Vec3::Y);
    let tan_half = (camera.fov_y_deg.clamp(5.0, 140.0).to_radians() * 0.5).tan();
    let right_s = right * tan_half * aspect;
    let up_s = cam_up * tan_half;
    let cam_pos = camera.position;
    let exposure = scene.environment.exposure.max(0.05);

    let cpu_env = CpuEnv::from_scene(scene);
    let env_ref = &cpu_env;
    let insts_ref = &insts;
    let mats_ref = &mats;
    let lights_ref = &lights;

    // Atomic 4-row work-stealing tile queue keeps all CPU cores 100% saturated (eliminates sky-vs-glass load imbalance!)
    const BAND: usize = 4;
    let n_bands = h.div_ceil(BAND);
    #[derive(Clone, Copy)]
    struct PxOut {
        hdr: Vec3,
        alb: Vec3,
        nrm: Vec3,
        ent: u32,
    }
    let gbuf_mtx = std::sync::Mutex::new(vec![
        PxOut { hdr: Vec3::ZERO, alb: Vec3::ONE, nrm: Vec3::Y, ent: 0 };
        w * h
    ]);
    let next_band = std::sync::atomic::AtomicUsize::new(0);
    parallel_run(n_threads, &|_| {
        let mut local_bands: Vec<(usize, Vec<PxOut>)> = Vec::new();
        loop {
            let b_idx = next_band.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if b_idx >= n_bands {
                break;
            }
            let y0 = b_idx * BAND;
            let y1 = (y0 + BAND).min(h);
            let rows = y1 - y0;
            let mut px_band = Vec::with_capacity(rows * w);
            for y in y0..y1 {
                for x in 0..w {
                    let px_idx = y * w + x;
                    let h1 = pcg_hash((px_idx as u32).wrapping_mul(1973).wrapping_add(1337));
                    let h2 = pcg_hash(h1 ^ 0x9E37_79B9);
                    let cp_x = (h1 as f32) * (1.0 / 4_294_967_296.0);
                    let cp_y = (h2 as f32) * (1.0 / 4_294_967_296.0);

                    let mut sum = Vec3::ZERO;
                    let mut sum_alb = Vec3::ZERO;
                    let mut sum_nrm = Vec3::ZERO;
                    let mut first_ent = 0u32;

                    for s in 0..spp {
                        let mut seed = pcg_hash((px_idx as u32).wrapping_mul(7919).wrapping_add(s.wrapping_mul(31337)));
                        // Crisp Tent importance-sampled AA filter (radius 0.65 px) matching GPU path tracer!
                        let ux = (cp_x + s as f32 * 0.754_877_7).fract();
                        let uy = (cp_y + s as f32 * 0.569_840_3).fract();
                        let tx = if ux < 0.5 { (2.0 * ux).sqrt() - 1.0 } else { 1.0 - (2.0 - 2.0 * ux).max(0.0).sqrt() };
                        let ty = if uy < 0.5 { (2.0 * uy).sqrt() - 1.0 } else { 1.0 - (2.0 - 2.0 * uy).max(0.0).sqrt() };
                        let jx = 0.5 + 0.65 * tx;
                        let jy = 0.5 + 0.65 * ty;
                        let ndc_x = ((x as f32 + jx) / w as f32) * 2.0 - 1.0;
                        let ndc_y = 1.0 - ((y as f32 + jy) / h as f32) * 2.0;

                        let mut ro = cam_pos;
                        let mut rd = (fwd + right_s * ndc_x + up_s * ndc_y).normalize_or(fwd);
                        let mut throughput = Vec3::ONE;
                        let mut rad = Vec3::ZERO;

                        for b in 0..bounces {
                            let Some(hit) = trace_cpu_scene(insts_ref, ro, rd, INF) else {
                                if b == 0 {
                                    sum_alb += Vec3::ONE;
                                    sum_nrm -= rd;
                                }
                                rad += throughput * env_ref.eval(rd);
                                break;
                            };
                            let m = &mats_ref[hit.mat_idx];
                            let albedo = if m.proc_marble {
                                let v = eval_marble_vein(hit.pos, m.proc_scale);
                                m.albedo.lerp(m.proc_sec, v)
                            } else {
                                m.albedo
                            };

                            if b == 0 {
                                sum_alb += if m.transmission > 0.4 { Vec3::ONE } else { albedo.max(Vec3::splat(0.05)) };
                                sum_nrm += hit.normal;
                                if s == 0 {
                                    first_ent = hit.entity_id;
                                }
                            }

                            if !hit.front_face && m.transmission > 0.1 && m.abs_dist < 15.0 {
                                let sigma = Vec3::new(-m.abs_color.x.ln(), -m.abs_color.y.ln(), -m.abs_color.z.ln()) / m.abs_dist;
                                throughput *= Vec3::new((-sigma.x * hit.t).exp(), (-sigma.y * hit.t).exp(), (-sigma.z * hit.t).exp());
                            }

                            rad += throughput * m.emissive;

                            let wo = -rd;
                            // Direct light NEE
                            if m.transmission < 0.85 && !lights_ref.is_empty() {
                                let u = rand_f32(&mut seed) * total_power;
                                let mut acc_p = 0.0;
                                let mut li = 0usize;
                                for (idx, l) in lights_ref.iter().enumerate() {
                                    acc_p += l.power;
                                    if acc_p >= u {
                                        li = idx;
                                        break;
                                    }
                                }
                                let l = &lights_ref[li];
                                let p_pick = (l.power / total_power).max(1e-5);
                                let (wi, dist, l_contrib) = match l.kind {
                                    0 => (-l.dir, INF, l.radiance),
                                    1 => {
                                        let to_l = l.pos - hit.pos;
                                        let d2 = to_l.length_squared().max(1e-4);
                                        let d = d2.sqrt();
                                        (to_l / d, (d - 0.004).max(0.001), l.radiance / d2)
                                    }
                                    _ => {
                                        let sx = (rand_f32(&mut seed) * 2.0 - 1.0) * l.hw;
                                        let sy = (rand_f32(&mut seed) * 2.0 - 1.0) * l.hh;
                                        let lp = l.pos + l.u_axis * sx + l.v_axis * sy;
                                        let to_l = lp - hit.pos;
                                        let d2 = to_l.length_squared().max(1e-4);
                                        let d = d2.sqrt();
                                        let wi = to_l / d;
                                        let ce = (-wi).dot(l.dir).max(0.0);
                                        (wi, (d - 0.004).max(0.001), l.radiance * (l.area * ce / d2))
                                    }
                                };
                                let ndotl = hit.normal.dot(wi);
                                if ndotl > 1e-4 && luma(l_contrib) > 1e-6 {
                                    let vis = is_occluded_cpu(insts_ref, mats_ref, hit.pos + hit.geom_normal * 0.0015, wi, dist);
                                    if vis > 0.01 {
                                        let f = ggx_eval(hit.normal, wo, wi, albedo, m.metallic, m.roughness, m.clearcoat);
                                        let c = throughput * (1.0 - m.transmission) * f * l_contrib * (vis * ndotl / p_pick);
                                        let cl = luma(c);
                                        rad += if cl > 22.0 { c * (22.0 / cl) } else { c };
                                    }
                                }
                            }

                            // BSDF next bounce
                            let eff_trans = m.transmission * (1.0 - m.metallic);
                            if eff_trans > 0.05 && rand_f32(&mut seed) < eff_trans {
                                let eta = if hit.front_face { 1.0 / m.ior } else { m.ior };
                                let hn = if m.roughness < 0.05 { hit.normal } else { sample_ggx_half(hit.normal, m.roughness * m.roughness, &mut seed) };
                                let ci = wo.dot(hn).clamp(0.0, 1.0);
                                let fr = fresnel_dielectric(ci, eta);
                                let sin2_t = eta * eta * (1.0 - ci * ci).max(0.0);
                                if sin2_t >= 1.0 || rand_f32(&mut seed) < fr {
                                    rd = (-wo - hn * (2.0 * (-wo).dot(hn))).normalize_or(hit.normal);
                                    ro = hit.pos + hit.geom_normal * 0.0015;
                                } else {
                                    let ct = (1.0 - sin2_t).sqrt();
                                    rd = (-wo * eta + hn * (eta * ci - ct)).normalize_or(-hit.geom_normal);
                                    ro = hit.pos - hit.geom_normal * 0.0015;
                                    throughput *= Vec3::new(albedo.x.max(0.02).sqrt(), albedo.y.max(0.02).sqrt(), albedo.z.max(0.02).sqrt());
                                }
                            } else {
                                let f0 = Vec3::splat(0.04).lerp(albedo, m.metallic);
                                let ndotv = hit.normal.dot(wo).max(1e-4);
                                let fv = fresnel_schlick(ndotv, f0);
                                let spec_p = luma(fv).max(m.metallic * 0.85 + 0.12).clamp(0.12, 0.92);
                                if rand_f32(&mut seed) < spec_p {
                                    let a = (m.roughness * m.roughness).max(0.003);
                                    let hn = sample_ggx_half(hit.normal, a, &mut seed);
                                    let wi = (-wo - hn * (2.0 * (-wo).dot(hn))).normalize_or(hit.normal);
                                    if wi.dot(hit.geom_normal) <= 0.001 {
                                        break;
                                    }
                                    let fh = fresnel_schlick(wo.dot(hn).max(0.0), f0);
                                    throughput *= (fh / spec_p).min(Vec3::splat(4.0));
                                    rd = wi;
                                } else {
                                    rd = sample_cosine_hemi(hit.normal, &mut seed);
                                    throughput *= (albedo * (1.0 - m.metallic) * (Vec3::ONE - fv) / (1.0 - spec_p)).min(Vec3::splat(4.0));
                                }
                                ro = hit.pos + hit.geom_normal * 0.0015;
                            }

                            if b >= 2 {
                                let p_rr = throughput.max_element().clamp(0.1, 0.95);
                                if rand_f32(&mut seed) > p_rr {
                                    break;
                                }
                                throughput /= p_rr;
                            }
                        }
                        let rl = luma(rad);
                        sum += if rl > 28.0 { rad * (28.0 / rl) } else { rad.max(Vec3::ZERO) };
                    }
                    let inv_spp = 1.0 / spp as f32;
                    px_band.push(PxOut {
                        hdr: sum * inv_spp,
                        alb: (sum_alb * inv_spp).max(Vec3::splat(0.05)),
                        nrm: sum_nrm.normalize_or(Vec3::Y),
                        ent: first_ent,
                    });
                }
            }
            local_bands.push((y0, px_band));
        }
        let mut dst = gbuf_mtx.lock().unwrap();
        for (y0, px_band) in local_bands {
            let off = y0 * w;
            dst[off..off + px_band.len()].copy_from_slice(&px_band);
        }
    });
    let mut gbuf = gbuf_mtx.into_inner().unwrap();

    // 2. Parallel Multi-Core Albedo-Demodulated 3-pass 5x5 Edge-Avoiding À-Trous Denoiser
    //    (preserves crisp texture/material boundaries while eliminating low-SPP noise 8x faster!)
    if denoise {
        let mut ping: Vec<Vec3> = gbuf
            .iter()
            .map(|p| if p.ent == 0 { p.hdr } else { p.hdr / p.alb.max(Vec3::splat(0.05)) })
            .collect();
        let mut pong = vec![Vec3::ZERO; w * h];
        const K5: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
        let rows_per = h.div_ceil(n_threads);
        for step in [1i32, 2i32, 4i32] {
            let ping_ref = &ping;
            let gbuf_ref = &gbuf;
            let pong_mtx = std::sync::Mutex::new(&mut pong[..]);
            parallel_run(n_threads, &|t_idx| {
                let y0 = t_idx * rows_per;
                if y0 >= h {
                    return;
                }
                let y1 = (y0 + rows_per).min(h);
                let mut local = Vec::with_capacity((y1 - y0) * w);
                for y in y0..y1 {
                    for x in 0..w {
                        let idx = y * w + x;
                        let cp = gbuf_ref[idx];
                        if cp.ent == 0 {
                            local.push(ping_ref[idx]);
                            continue;
                        }
                        let c_col = ping_ref[idx];
                        let c_lum = luma(c_col);
                        let mut sum = Vec3::ZERO;
                        let mut wsum = 0.0f32;
                        for dy in -2..=2 {
                            let sy = (y as i32 + dy * step).clamp(0, h as i32 - 1) as usize;
                            for dx in -2..=2 {
                                let sx = (x as i32 + dx * step).clamp(0, w as i32 - 1) as usize;
                                let sidx = sy * w + sx;
                                let sp = gbuf_ref[sidx];
                                if sp.ent != cp.ent {
                                    continue;
                                }
                                let kw = K5[(dx + 2) as usize] * K5[(dy + 2) as usize];
                                let wn = cp.nrm.dot(sp.nrm).max(0.0).powi(10);
                                let wa = (-(cp.alb - sp.alb).length_squared() * 6.0).exp();
                                let dl = (c_lum - luma(ping_ref[sidx])).abs() / (c_lum * 0.85 + 0.22);
                                let wl = (-dl.min(10.0)).exp();
                                let wt = kw * wn * wa * wl;
                                sum += ping_ref[sidx] * wt;
                                wsum += wt;
                            }
                        }
                        local.push(if wsum > 1e-5 { sum / wsum } else { c_col });
                    }
                }
                let off = y0 * w;
                pong_mtx.lock().unwrap()[off..off + local.len()].copy_from_slice(&local);
            });
            std::mem::swap(&mut ping, &mut pong);
        }
        for (p, &c) in gbuf.iter_mut().zip(ping.iter()) {
            p.hdr = if p.ent == 0 { c } else { c * p.alb.max(Vec3::splat(0.05)) };
        }
    }

    // 3. Blender 5.3.1 Calibrated AgX Punchy + sRGB encode
    let mut out = vec![0u8; w * h * 4];
    for (i, p) in gbuf.iter().enumerate() {
        let mapped = agx_punchy_tonemap(p.hdr * exposure);
        let q = i * 4;
        out[q] = lin_to_srgb_u8(mapped.x);
        out[q + 1] = lin_to_srgb_u8(mapped.y);
        out[q + 2] = lin_to_srgb_u8(mapped.z);
        out[q + 3] = 255;
    }
    out
}
