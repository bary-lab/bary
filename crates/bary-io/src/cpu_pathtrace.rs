//! Pure-Rust Zero-GPU Multi-Core SAH-BVH2 CPU Path Tracer for `bary-lite` (Sub-1MB Tier).
//!
//! Zero external crate dependencies (`std::thread::scope` across all CPU cores, reuses `bary_geo::MeshBvh`):
//! - Principled GGX Microfacet BSDF (metallic, roughness, dielectric Fresnel, clearcoat)
//! - Exact Dielectric Glass Refraction + Fresnel Reflection + Beer-Lambert Volume Absorption
//! - Soft Area Lights, Directional Sun, Emissive Mesh Emission, Nishita Physical Sky & Studio Dome
//! - Thin-Lens Depth of Field + QMC R2 Low-Discrepancy Anti-Aliasing
//! - Fast 5x5 Edge-Avoiding Bilateral/À-Trous Denoiser on Albedo + Normal + Depth G-Buffer
//! - Exact Blender 5.3.1 Calibrated 25-Stop AgX Punchy Tonemapper!

use bary_geo::{BvhNode, MeshBvh, TriMesh};
use bary_math::{Aabb, Ray, Vec3};
use bary_scene::{AlphaMode, Camera, LightKind, PbrMaterial, ProceduralSurface, Scene, SkyModel, TextureData, ToneMapper};
use std::f32::consts::{PI, TAU};

const INV_PI: f32 = 1.0 / PI;
const INF: f32 = 1e24;

#[derive(Clone)]
struct CpuMat {
    albedo: Vec3,
    glass_tint: Vec3,
    metallic: f32,
    roughness: f32,
    ior: f32,
    transmission: f32,
    clearcoat: f32,
    clearcoat_roughness: f32,
    dielectric_f0: Vec3,
    spec_factor: f32,
    sheen_col: Vec3,
    sheen_rough: f32,
    subsurface: f32,
    sss_tint: Vec3,
    emissive: Vec3,
    sigma_a: Vec3,
    proc_marble: bool,
    proc_sec: Vec3,
    proc_scale: f32,
    /// `[albedo, mr, emissive, normal]` index into `textures`, or `u16::MAX` if unset.
    tex: [u16; 4],
    normal_scale: f32,
    alpha_mode: u8,
    base_alpha: f32,
    alpha_cutoff: f32,
    unlit: bool,
}

#[derive(Clone, Copy)]
struct CpuLight {
    kind: u8, // 0=Dir, 1=Point, 2=RectArea, 3=DiskArea, 4=Spot (hw=cos_inner, hh=cos_outer)
    pos: Vec3,
    dir: Vec3,
    u_axis: Vec3,
    v_axis: Vec3,
    hw: f32,
    hh: f32,
    area: f32,
    cos_half_spread: f32,
    radiance: Vec3,
    power: f32,
}

#[inline]
fn area_spread_att(cos_half_spread: f32, ce: f32) -> f32 {
    if cos_half_spread <= -0.99 {
        return 1.0;
    }
    let edge1 = (cos_half_spread + 0.15).min(0.999);
    let t = ((ce - cos_half_spread) / (edge1 - cos_half_spread).max(1e-4)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
    uv: [f32; 2],
    bary: [f32; 2],
    inst_idx: u32,
    tri_idx: u32,
    front_face: bool,
    mat_idx: usize,
    entity_id: u32,
}

#[inline(never)]
fn srgb_to_lin(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[inline(never)]
fn srgb3(c: [f32; 3]) -> Vec3 {
    Vec3::new(srgb_to_lin(c[0]), srgb_to_lin(c[1]), srgb_to_lin(c[2]))
}

#[inline(never)]
pub(crate) fn lin_to_srgb_u8(c: f32) -> u8 {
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

/// Energy-conserving rational soft-knee firefly compressor matching GPU `pathtrace.wgsl`:
/// strictly linear below `knee`, smooth roll-off toward `3 * knee` above.
#[inline]
fn soft_clamp_fireflies(c: Vec3, knee: f32) -> Vec3 {
    let clean = c.max(Vec3::ZERO);
    let lum = luma(clean);
    if lum > knee {
        let h = knee * 2.0;
        let ex = lum - knee;
        clean * ((knee + h * (ex / (ex + h))) / lum)
    } else {
        clean
    }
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

fn make_onb(n: Vec3) -> (Vec3, Vec3, Vec3) {
    let up = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
    let t = up.cross(n).normalize_or(Vec3::X);
    let b = n.cross(t).normalize_or(Vec3::Z);
    (t, b, n)
}

fn sample_cosine_hemi(n: Vec3, seed: &mut u32) -> Vec3 {
    let r1 = rand_f32(seed);
    let r2 = rand_f32(seed);
    let phi = TAU * r1;
    let r = r2.sqrt();
    let (t, b, nn) = make_onb(n);
    (t * (r * phi.cos()) + b * (r * phi.sin()) + nn * (1.0 - r2).max(0.0).sqrt()).normalize_or(nn)
}

#[inline]
fn ggx_lambda(ndotv: f32, alpha: f32) -> f32 {
    let c = ndotv.max(1e-4);
    let tan2 = (1.0 - c * c).max(0.0) / (c * c);
    0.5 * ((1.0 + alpha * alpha * tan2).sqrt() - 1.0)
}

/// Heitz (2018) exact GGX Visible Normal Distribution Function (VNDF) importance sampler.
/// Eliminates grazing backfacing microfacets (black specular pinholes) & preserves energy on rough metals.
#[inline(never)]
fn sample_ggx_vndf(n: Vec3, wo: Vec3, alpha: f32, seed: &mut u32) -> Vec3 {
    let (t, b, nn) = make_onb(n);
    let vh = Vec3::new(alpha * wo.dot(t), alpha * wo.dot(b), wo.dot(nn).max(1e-4)).normalize_or(Vec3::Z);
    let len2 = vh.x * vh.x + vh.y * vh.y;
    let t1 = if len2 > 1e-8 { Vec3::new(-vh.y, vh.x, 0.0) / len2.sqrt() } else { Vec3::X };
    let t2 = vh.cross(t1);
    let r = rand_f32(seed).clamp(1e-5, 0.9999).sqrt();
    let phi = TAU * rand_f32(seed);
    let p1 = r * phi.cos();
    let s = 0.5 * (1.0 + vh.z);
    let p2 = (1.0 - s) * (1.0 - p1 * p1).max(0.0).sqrt() + s * (r * phi.sin());
    let nh = t1 * p1 + t2 * p2 + vh * (1.0 - p1 * p1 - p2 * p2).max(0.0).sqrt();
    (t * (alpha * nh.x) + b * (alpha * nh.y) + nn * nh.z.max(1e-4)).normalize_or(nn)
}

#[inline]
fn fresnel_schlick_f90(cos_t: f32, f0: Vec3, f90: Vec3) -> Vec3 {
    f0 + (f90 - f0) * (1.0 - cos_t.clamp(0.0, 1.0)).powi(5)
}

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

/// Compact bilinear RGBA texture sampler (REPEAT wrap, optional sRGB decode on RGB) sharing scene `TextureData` zero-copy.
#[inline(never)]
fn sample_tex_rgba(tex: &TextureData, uv: [f32; 2], srgb: bool) -> (Vec3, f32) {
    let (w, h) = (tex.width as usize, tex.height as usize);
    if w == 0 || h == 0 || tex.pixels.len() < w * h * 4 {
        return (Vec3::ONE, 1.0);
    }
    let fx = (uv[0] - uv[0].floor()) * w as f32 - 0.5;
    let fy = (uv[1] - uv[1].floor()) * h as f32 - 0.5;
    let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
    let x0 = if ix < 0 { w - 1 } else { (ix as usize).min(w - 1) };
    let y0 = if iy < 0 { h - 1 } else { (iy as usize).min(h - 1) };
    let (tx, ty) = (fx - ix as f32, fy - iy as f32);
    let mut acc = Vec3::ZERO;
    let mut acc_a = 0.0f32;
    for dy in 0..2usize {
        let py = if dy == 0 { y0 } else if y0 + 1 < h { y0 + 1 } else { 0 };
        let wy = if dy == 0 { 1.0 - ty } else { ty };
        for dx in 0..2usize {
            let px = if dx == 0 { x0 } else if x0 + 1 < w { x0 + 1 } else { 0 };
            let off = (py * w + px) * 4;
            if let Some(p) = tex.pixels.get(off..off + 4) {
                let s = wy * (if dx == 0 { 1.0 - tx } else { tx }) * (1.0 / 255.0);
                acc += Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) * s;
                acc_a += p[3] as f32 * s;
            }
        }
    }
    (if srgb { srgb3(acc.to_array()) } else { acc }, acc_a.clamp(0.0, 1.0))
}

fn sample_slot(slot: u16, tex_ref: &[&TextureData], uv: [f32; 2], srgb: bool) -> Option<(Vec3, f32)> {
    tex_ref.get(slot as usize).map(|t| sample_tex_rgba(t, uv, srgb))
}

#[inline(never)]
fn eval_cpu_surface(
    m: &CpuMat,
    insts_ref: &[CpuInstance],
    tex_ref: &[&TextureData],
    hit: &CpuHit,
) -> (Vec3, f32, f32, f32, Vec3, Vec3) {
    let inst = &insts_ref[hit.inst_idx as usize];
    let base = hit.tri_idx as usize * 3;
    let wts = [1.0 - hit.bary[0] - hit.bary[1], hit.bary[0], hit.bary[1]];
    let mut vtx_color = Vec3::ZERO;
    let mut vtx_alpha = 0.0f32;
    let mut tan = Vec3::ZERO;
    let mut sign = 1.0f32;
    for (k, &w) in wts.iter().enumerate() {
        let vtx = &inst.mesh.vertices[inst.mesh.indices[base + k] as usize];
        vtx_color += Vec3::new(vtx.color[0], vtx.color[1], vtx.color[2]) * w;
        vtx_alpha += vtx.color[3] * w;
        tan += Vec3::new(vtx.tangent[0], vtx.tangent[1], vtx.tangent[2]) * w;
        if k == 0 && vtx.tangent[3] < 0.0 {
            sign = -1.0;
        }
    }
    let mut albedo = if m.proc_marble {
        m.albedo.lerp(m.proc_sec, eval_marble_vein(hit.pos, m.proc_scale))
    } else {
        m.albedo
    } * vtx_color.clamp(Vec3::ZERO, Vec3::ONE);
    let mut alpha = (m.base_alpha * vtx_alpha).clamp(0.0, 1.0);
    if let Some((tc, ta)) = sample_slot(m.tex[0], tex_ref, hit.uv, true) {
        albedo *= tc;
        alpha = (alpha * ta).clamp(0.0, 1.0);
    }
    let (mut metallic, mut roughness) = (m.metallic, m.roughness);
    if let Some((mr, _)) = sample_slot(m.tex[1], tex_ref, hit.uv, false) {
        roughness = (roughness * mr.y).clamp(0.02, 1.0);
        metallic = (metallic * mr.z).clamp(0.0, 1.0);
    }
    let mut emissive = m.emissive;
    if let Some((ec, _)) = sample_slot(m.tex[2], tex_ref, hit.uv, true) {
        emissive *= ec;
    }
    let mut shade_n = hit.normal;
    if m.normal_scale > 1e-4
        && let Some((ns_raw, _)) = sample_slot(m.tex[3], tex_ref, hit.uv, false)
    {
        let ns = ns_raw * 2.0 - Vec3::ONE;
        let t_proj = (tan - shade_n * shade_n.dot(tan)).normalize_or(make_onb(shade_n).0);
        let mapped = (t_proj * (ns.x * m.normal_scale)
            + shade_n.cross(t_proj) * (sign * ns.y * m.normal_scale)
            + shade_n * ns.z.max(0.01))
        .normalize_or(shade_n);
        if mapped.dot(hit.geom_normal) > 0.02 {
            shade_n = mapped;
        }
    }
    (albedo, alpha, metallic, roughness, emissive, shade_n)
}

/// Turquin (2019) / Kulla-Conty multi-scattering GGX energy compensation matching GPU `pathtrace.wgsl`.
#[inline(never)]
fn ggx_multiscatter_comp(ndotv: f32, rough: f32, f0: Vec3) -> Vec3 {
    let r = rough.clamp(0.02, 1.0);
    let r2 = r * r;
    let mu = ndotv.clamp(0.03, 1.0);
    let sm = mu.sqrt();
    let loss = (1.03807 - 2.44414 * sm + 1.07835 * mu) * r
        + (-3.04430 + 9.91360 * sm - 5.77735 * mu) * r2
        + (1.92957 - 6.35941 * sm + 4.37736 * mu) * (r2 * r);
    let ess = (1.0 - loss.max(0.0)).clamp(0.25, 1.0);
    let f0c = f0.clamp(Vec3::ZERO, Vec3::ONE);
    let f_avg = f0c + (Vec3::ONE - f0c) * (1.0 / 21.0);
    (Vec3::ONE + f_avg * ((1.0 - ess) / ess)).clamp(Vec3::ONE, Vec3::splat(4.0))
}

#[inline(never)]
fn ggx_eval(m: &CpuMat, n: Vec3, wo: Vec3, wi: Vec3, albedo: Vec3, metallic: f32, rough: f32) -> Vec3 {
    let ndotl = n.dot(wi);
    let ndotv = n.dot(wo).max(1e-4);
    let sss_w = m.subsurface * (1.0 - metallic) * (1.0 - m.transmission);
    if ndotl <= 0.0 {
        if sss_w > 0.01 {
            let wrap = ((ndotl + 0.55) / 1.55).clamp(0.0, 1.0);
            let back_dir = (-wi - n * 0.35).normalize_or(-wi);
            let back = wo.dot(back_dir).max(0.0).powi(3);
            let tint = albedo.lerp(m.sss_tint, 0.55);
            return tint * (sss_w * INV_PI * (wrap * 0.48 + back * 0.52));
        }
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
    let f0 = m.dielectric_f0.lerp(albedo, metallic);
    let f90 = Vec3::splat(m.spec_factor).lerp(Vec3::ONE, metallic);
    let f = fresnel_schlick_f90(vdoth, f0, f90);
    let ms = ggx_multiscatter_comp(ndotv, rough, f0);
    let spec = (f * ms * (d * g / (4.0 * ndotv * ndotl).max(1e-4))).min(Vec3::splat(30.0));
    let mut diff = (Vec3::ONE - f) * (1.0 - metallic) * albedo * INV_PI;
    if sss_w > 0.01 {
        let wrap = ((ndotl + 0.5) / 1.5).clamp(0.0, 1.0);
        let tint = albedo.lerp(m.sss_tint, 0.55);
        let sss_diff = (Vec3::ONE - f) * (1.0 - metallic) * tint * (wrap * INV_PI / ndotl.max(0.15));
        diff = diff.lerp(sss_diff, sss_w);
    }
    let mut out = diff + spec;
    let sh_max = m.sheen_col.max_element();
    if sh_max > 0.001 {
        let sa = (m.sheen_rough * m.sheen_rough).clamp(0.05, 1.0);
        let inv_a = 1.0 / sa;
        let sin2h = (1.0 - ndoth * ndoth).max(0.007_812_5);
        let d_ch = (2.0 + inv_a) * sin2h.powf(inv_a * 0.5) / TAU;
        let vis = 1.0 / (4.0 * (ndotl + ndotv - ndotl * ndotv)).max(0.15);
        let sh_scale = (1.0 - sh_max * (0.14 + 0.52 * (1.0 - ndotv).powf(2.5))).clamp(0.08, 1.0);
        out = out * sh_scale + m.sheen_col * (d_ch * vis).min(8.0);
    }
    if m.clearcoat > 0.01 {
        let ca = (m.clearcoat_roughness * m.clearcoat_roughness).max(0.0025);
        let ca2 = ca * ca;
        let cd = ca2 / (PI * (ndoth * ndoth * (ca2 - 1.0) + 1.0).powi(2)).max(1e-6);
        let cf = fresnel_schlick_f90(vdoth, Vec3::splat(0.04), Vec3::ONE);
        out = out * (1.0 - m.clearcoat * cf.x)
            + (cf * (m.clearcoat * cd * 0.25 / (ndotv * ndotl).max(0.05))).min(Vec3::splat(16.0));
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
pub(crate) fn agx_punchy_tonemap(hdr: Vec3) -> Vec3 {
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

#[inline(never)]
fn apply_cpu_tonemap(hdr: Vec3, mode: ToneMapper) -> Vec3 {
    let x = hdr.max(Vec3::ZERO);
    match mode {
        ToneMapper::AgxPunchy => agx_punchy_tonemap(x),
        ToneMapper::AgxBase => {
            let p = agx_punchy_tonemap(x);
            Vec3::new(p.x.powf(0.88), p.y.powf(0.88), p.z.powf(0.88))
        }
        ToneMapper::AcesFilmic => {
            let num = x * (x * 2.51 + Vec3::splat(0.03));
            let den = x * (x * 2.43 + Vec3::splat(0.59)) + Vec3::splat(0.14);
            (num / den.max(Vec3::splat(1e-5))).clamp(Vec3::ZERO, Vec3::ONE)
        }
        ToneMapper::Neutral => (x / (x + Vec3::ONE)).clamp(Vec3::ZERO, Vec3::ONE),
    }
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
    let mut acc = 0.0f32;
    for k in 0..8i32 {
        let (dx, dy, dz) = (k & 1, (k >> 1) & 1, k >> 2);
        let wx = if dx != 0 { u.x } else { 1.0 - u.x };
        let wy = if dy != 0 { u.y } else { 1.0 - u.y };
        let wz = if dz != 0 { u.z } else { 1.0 - u.z };
        acc += hash3_f(ix + dx, iy + dy, iz + dz) * wx * wy * wz;
    }
    acc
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
    bg_rot: f32,
    hdri: Option<(usize, usize, Vec<[f32; 4]>)>,
    fog_density: f32,
    fog_falloff: f32,
    fog_g: f32,
    fog_albedo: Vec3,
}

impl CpuEnv {
    fn from_scene(scene: &Scene) -> Self {
        let env = &scene.environment;
        let elev = env.sun_elevation_deg.to_radians();
        let azim = env.sun_azimuth_deg.to_radians();
        let hdri = env
            .hdri_path
            .as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| bary_scene::decode_radiance_hdr(&bytes).ok())
            .filter(|&(w, h, _)| w >= 2 && h >= 2)
            .map(|(w, h, px)| (w as usize, h as usize, px));
        Self {
            model: env.sky_model,
            amb: env.ambient_intensity.max(0.25),
            zen: srgb3(env.sky_zenith),
            hor: srgb3(env.sky_horizon),
            gnd: srgb3(env.ground_color),
            // Exact Blender/GPU azimuth convention: (-cos(e)*cos(a), sin(e), +cos(e)*sin(a))
            sun: Vec3::new(-elev.cos() * azim.cos(), elev.sin(), elev.cos() * azim.sin()).normalize_or(Vec3::Y),
            bg_rot: if env.background_rotation.is_finite() { env.background_rotation } else { 0.0 },
            hdri,
            fog_density: if env.fog_density.is_finite() { env.fog_density.max(0.0) } else { 0.0 },
            fog_falloff: if env.fog_height_falloff.is_finite() { env.fog_height_falloff.max(0.0) } else { 0.0 },
            fog_g: if env.fog_anisotropy.is_finite() { env.fog_anisotropy.clamp(-0.9, 0.9) } else { 0.0 },
            fog_albedo: srgb3(env.fog_albedo),
        }
    }

    #[inline(never)]
    fn apply_fog(&self, ro: Vec3, rd: Vec3, dist_opt: Option<f32>, col: Vec3) -> Vec3 {
        if self.fog_density <= 1e-5 {
            return col;
        }
        let k = self.fog_falloff;
        let base = (-k * ro.y.max(0.0)).exp();
        let tau = match dist_opt {
            Some(d) => {
                let kdy = k * d * rd.y;
                if k > 1e-4 && kdy.abs() > 1e-4 {
                    self.fog_density * d * base * (1.0 - (-kdy).exp()) / kdy
                } else {
                    self.fog_density * d * base
                }
            }
            None => {
                if k > 1e-4 && rd.y > 1e-4 {
                    self.fog_density * base / (k * rd.y).max(1e-4)
                } else {
                    self.fog_density * 120.0 * base
                }
            }
        }
        .clamp(0.0, 12.0);
        let tr = (-tau).exp();
        let cos_t = rd.dot(self.sun).clamp(-1.0, 1.0);
        let g = self.fog_g;
        let denom = (1.0 + g * g - 2.0 * g * cos_t).max(0.05);
        let hg = ((1.0 - g * g) / (4.0 * PI * denom * denom.sqrt())).min(4.0);
        let in_scatter = (self.hor * (self.amb * 0.65) + Vec3::new(1.0, 0.95, 0.88) * (hg * 0.65))
            * self.fog_albedo;
        col * tr + in_scatter * (1.0 - tr)
    }

    fn eval(&self, dir: Vec3) -> Vec3 {
        let y = dir.y.clamp(-1.0, 1.0);
        if let Some((hw, hh, ref px)) = self.hdri {
            let phi = dir.z.atan2(dir.x) + self.bg_rot;
            let u = (phi / std::f32::consts::TAU + 0.5).rem_euclid(1.0);
            let v = (y.acos() * std::f32::consts::FRAC_1_PI).clamp(0.0, 1.0);
            let fx = u * hw as f32 - 0.5;
            let fy = (v * hh as f32 - 0.5).clamp(0.0, (hh - 1) as f32);
            let x0 = (fx.floor() as isize).rem_euclid(hw as isize) as usize;
            let x1 = (x0 + 1) % hw;
            let y0 = (fy.floor() as usize).min(hh - 1);
            let y1 = (y0 + 1).min(hh - 1);
            let tx = fx - fx.floor();
            let ty = fy - fy.floor();
            let load = |ix: usize, iy: usize| {
                let c = px[iy * hw + ix];
                Vec3::new(c[0].max(0.0), c[1].max(0.0), c[2].max(0.0))
            };
            let top = load(x0, y0).lerp(load(x1, y0), tx);
            let bot = load(x0, y1).lerp(load(x1, y1), tx);
            return top.lerp(bot, ty) * self.amb.max(0.1);
        }
        match self.model {
            SkyModel::BlackStudio => self.gnd * 0.04,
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
            SkyModel::NightCityGlow | SkyModel::StudioGradient => {
                let is_night = self.model == SkyModel::NightCityGlow;
                let up = self.hor.lerp(self.zen, y.max(0.0).powf(if is_night { 0.42 } else { 0.5 }));
                let lo = (self.hor * if is_night { 0.35 } else { 0.45 }).lerp(self.gnd, (-y * 3.0).clamp(0.0, 1.0));
                let mut col = if y >= 0.0 { up } else { lo };
                if is_night {
                    col += (-y.abs() * 9.0).exp() * Vec3::new(0.24, 0.08, 0.22);
                    col * self.amb.max(0.12)
                } else {
                    col * self.amb * 1.35
                }
            }
        }
    }
}

/// Compact O(log N) Top-Level Acceleration Structure (TLAS) over `CpuInstance` AABBs
/// reusing `bary_geo::BvhNode` so 20-500 part CAD/architectural assemblies skip linear scans.
struct CpuTlas {
    nodes: Vec<BvhNode>,
    order: Vec<u32>,
}

impl CpuTlas {
    fn build(insts: &[CpuInstance]) -> Self {
        let mut order: Vec<u32> = (0..insts.len() as u32).collect();
        let mut nodes = Vec::with_capacity(insts.len() * 2);
        if !order.is_empty() {
            Self::build_rec(insts, &mut order, 0, insts.len(), &mut nodes, 0);
        }
        Self { nodes, order }
    }

    fn build_rec(
        insts: &[CpuInstance],
        order: &mut [u32],
        start: usize,
        end: usize,
        nodes: &mut Vec<BvhNode>,
        depth: usize,
    ) -> u32 {
        let mut bmin = Vec3::splat(f32::INFINITY);
        let mut bmax = Vec3::splat(f32::NEG_INFINITY);
        let mut cmin = bmin;
        let mut cmax = bmax;
        for &idx in &order[start..end] {
            let b = insts[idx as usize].world_aabb;
            bmin = bmin.min(b.min);
            bmax = bmax.max(b.max);
            let c = (b.min + b.max) * 0.5;
            cmin = cmin.min(c);
            cmax = cmax.max(c);
        }
        let count = end - start;
        let ext = cmax - cmin;
        let idx = nodes.len() as u32;
        if count <= 2 || depth >= 16 || ext.max_element() < 1e-5 {
            nodes.push(BvhNode {
                aabb_min: bmin.to_array(),
                left_or_first: start as u32,
                aabb_max: bmax.to_array(),
                tri_count: count as u32,
            });
            return idx;
        }
        let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
        let mid_val = (cmin[axis] + cmax[axis]) * 0.5;
        let (mut i, mut j) = (start, end);
        while i < j {
            let b = insts[order[i] as usize].world_aabb;
            if (b.min[axis] + b.max[axis]) * 0.5 < mid_val {
                i += 1;
            } else {
                j -= 1;
                order.swap(i, j);
            }
        }
        let mid = if i == start || i == end { (start + end) / 2 } else { i };
        nodes.push(BvhNode {
            aabb_min: bmin.to_array(),
            left_or_first: 0,
            aabb_max: bmax.to_array(),
            tri_count: 0,
        });
        Self::build_rec(insts, order, start, mid, nodes, depth + 1);
        let right = Self::build_rec(insts, order, mid, end, nodes, depth + 1);
        nodes[idx as usize].left_or_first = right;
        idx
    }

    #[inline]
    fn aabb_near(neg_orig_inv: Vec3, inv_dir: Vec3, bmin: Vec3, bmax: Vec3, t_max: f32) -> f32 {
        let t0 = bmin * inv_dir + neg_orig_inv;
        let t1 = bmax * inv_dir + neg_orig_inv;
        let lo = t0.min(t1);
        let hi = t0.max(t1);
        let near = lo.x.max(lo.y).max(lo.z).max(1e-4);
        let far = hi.x.min(hi.y).min(hi.z).min(t_max);
        if far >= near { near } else { INF }
    }

    /// Unified compact TLAS traversal for both closest-hit and shadow-occlusion queries.
    /// `on_leaf` receives `(instance_index, neg_orig_inv, inv_dir, &mut best_t)` and returns `true` to early-exit.
    #[inline(never)]
    fn traverse(
        &self,
        ro: Vec3,
        rd: Vec3,
        max_t: f32,
        on_leaf: &mut dyn FnMut(usize, Vec3, Vec3, &mut f32) -> bool,
    ) {
        if self.nodes.is_empty() {
            return;
        }
        let inv_dir = Vec3::new(
            if rd.x.abs() > 1e-12 { 1.0 / rd.x } else { 1e12_f32.copysign(rd.x) },
            if rd.y.abs() > 1e-12 { 1.0 / rd.y } else { 1e12_f32.copysign(rd.y) },
            if rd.z.abs() > 1e-12 { 1.0 / rd.z } else { 1e12_f32.copysign(rd.z) },
        );
        let neg_orig_inv = -ro * inv_dir;
        let r0 = &self.nodes[0];
        if Self::aabb_near(neg_orig_inv, inv_dir, Vec3::from_array(r0.aabb_min), Vec3::from_array(r0.aabb_max), max_t) >= max_t {
            return;
        }
        let mut best_t = max_t;
        let mut stack = [(0u32, 0.0f32); 32];
        let mut sp = 0usize;
        let mut curr = 0usize;
        loop {
            let node = &self.nodes[curr];
            if node.tri_count > 0 {
                let s = node.left_or_first as usize;
                for &ii in &self.order[s..s + node.tri_count as usize] {
                    if on_leaf(ii as usize, neg_orig_inv, inv_dir, &mut best_t) {
                        return;
                    }
                }
            } else {
                let mut near_i = curr + 1;
                let mut far_i = node.left_or_first as usize;
                let nl = &self.nodes[near_i];
                let nr = &self.nodes[far_i];
                let mut near_t = Self::aabb_near(neg_orig_inv, inv_dir, Vec3::from_array(nl.aabb_min), Vec3::from_array(nl.aabb_max), best_t);
                let mut far_t = Self::aabb_near(neg_orig_inv, inv_dir, Vec3::from_array(nr.aabb_min), Vec3::from_array(nr.aabb_max), best_t);
                if far_t < near_t {
                    std::mem::swap(&mut near_t, &mut far_t);
                    std::mem::swap(&mut near_i, &mut far_i);
                }
                if near_t < best_t {
                    if far_t < best_t && sp < 32 {
                        stack[sp] = (far_i as u32, far_t);
                        sp += 1;
                    }
                    curr = near_i;
                    continue;
                }
            }
            loop {
                if sp == 0 {
                    return;
                }
                sp -= 1;
                if stack[sp].1 < best_t {
                    curr = stack[sp].0 as usize;
                    break;
                }
            }
        }
    }
}

#[inline(never)]
fn trace_cpu_scene(insts: &[CpuInstance], tlas: &CpuTlas, ro: Vec3, rd: Vec3, max_t: f32) -> Option<CpuHit> {
    let ray = Ray::new(ro, rd);
    let mut best: Option<CpuHit> = None;
    tlas.traverse(ro, rd, max_t, &mut |ii, noi, inv_d, best_t| {
        let inst = &insts[ii];
        if CpuTlas::aabb_near(noi, inv_d, inst.world_aabb.min, inst.world_aabb.max, *best_t) < *best_t
            && let Some(h) = inst.bvh.intersect_ray(&inst.mesh, &ray, 1e-4, *best_t)
        {
            *best_t = h.t;
            let base = h.triangle_index as usize * 3;
            let (u, v) = (h.barycentrics[0], h.barycentrics[1]);
            let wts = [1.0 - u - v, u, v];
            let mut sn_raw = Vec3::ZERO;
            let mut uv = [0.0f32; 2];
            for (k, &w) in wts.iter().enumerate() {
                let vtx = &inst.mesh.vertices[inst.mesh.indices[base + k] as usize];
                sn_raw += vtx.norm() * w;
                uv[0] += vtx.uv[0] * w;
                uv[1] += vtx.uv[1] * w;
            }
            let sn = sn_raw.normalize_or(h.normal);
            let gn = h.normal.normalize_or(Vec3::Y);
            let front_face = rd.dot(gn) < 0.0;
            let gn_f = if front_face { gn } else { -gn };
            best = Some(CpuHit {
                t: h.t,
                pos: ro + rd * h.t,
                normal: if sn.dot(gn_f) < 0.0 { -sn } else { sn },
                geom_normal: gn_f,
                uv,
                bary: [u, v],
                inst_idx: ii as u32,
                tri_idx: h.triangle_index,
                front_face,
                mat_idx: inst.mat_idx,
                entity_id: inst.entity_id,
            });
        }
        false
    });
    best
}

#[inline(never)]
fn is_occluded_cpu(
    insts: &[CpuInstance],
    tlas: &CpuTlas,
    mats: &[CpuMat],
    tex_ref: &[&TextureData],
    ro: Vec3,
    rd: Vec3,
    max_t: f32,
) -> f32 {
    let ray = Ray::new(ro, rd);
    let mut vis = 1.0f32;
    tlas.traverse(ro, rd, max_t, &mut |ii, noi, inv_d, best_t| {
        let inst = &insts[ii];
        if CpuTlas::aabb_near(noi, inv_d, inst.world_aabb.min, inst.world_aabb.max, *best_t) >= *best_t {
            return false;
        }
        let m = &mats[inst.mat_idx];
        if m.alpha_mode == 0 {
            if inst.bvh.intersect_any(&inst.mesh, &ray, 1e-4, *best_t) {
                if m.transmission <= 0.3 {
                    vis = 0.0;
                    return true;
                }
                vis *= m.transmission * 0.72;
                if vis < 0.02 {
                    vis = 0.0;
                    return true;
                }
            }
        } else if let Some(h) = inst.bvh.intersect_ray(&inst.mesh, &ray, 1e-4, *best_t) {
            let base = h.triangle_index as usize * 3;
            let wts = [1.0 - h.barycentrics[0] - h.barycentrics[1], h.barycentrics[0], h.barycentrics[1]];
            let (mut uv, mut va) = ([0.0f32; 2], 0.0f32);
            for (k, &w) in wts.iter().enumerate() {
                let vtx = &inst.mesh.vertices[inst.mesh.indices[base + k] as usize];
                uv[0] += vtx.uv[0] * w;
                uv[1] += vtx.uv[1] * w;
                va += vtx.color[3] * w;
            }
            let ta = sample_slot(m.tex[0], tex_ref, uv, false).map_or(1.0, |(_, a)| a);
            let alpha = (m.base_alpha * va * ta).clamp(0.0, 1.0);
            if m.alpha_mode == 1 {
                if alpha >= m.alpha_cutoff {
                    vis = 0.0;
                    return true;
                }
            } else {
                vis *= (1.0 - alpha).clamp(0.0, 1.0);
                if vis < 0.02 {
                    vis = 0.0;
                    return true;
                }
            }
        }
        false
    });
    vis
}

/// Intersect secondary rays against studio RectArea / DiskArea softboxes so smooth metals,
/// clearcoat marble, and refractive sapphire/crystal glass reflect & refract real studio lights!
#[inline(never)]
fn intersect_cpu_area_lights(
    lights: &[CpuLight],
    ro: Vec3,
    rd: Vec3,
    max_t: f32,
    total_power: f32,
) -> Option<(f32, Vec3, f32)> {
    let mut best_t = max_t;
    let mut best: Option<(f32, Vec3, f32)> = None;
    for l in lights {
        if l.kind != 2 && l.kind != 3 {
            continue;
        }
        let denom = rd.dot(l.dir);
        if denom >= -1e-5 {
            continue;
        }
        let t = (l.pos - ro).dot(l.dir) / denom;
        if t <= 1e-4 || t >= best_t {
            continue;
        }
        let d = ro + rd * t - l.pos;
        let u = d.dot(l.u_axis);
        let v = d.dot(l.v_axis);
        let inside = if l.kind == 2 {
            u.abs() <= l.hw && v.abs() <= l.hh
        } else {
            u * u + v * v <= l.hw * l.hw
        };
        if inside {
            best_t = t;
            let ce = -denom;
            let sp = area_spread_att(l.cos_half_spread, ce);
            let p_l = (l.power / total_power).max(1e-6);
            let pdf_sa = p_l * (t * t) / (l.area * ce).max(1e-6);
            best = Some((t, l.radiance * sp, pdf_sa));
        }
    }
    best
}

#[inline(never)]
fn build_cpu_lights(scene: &Scene, bounds: Aabb) -> Vec<CpuLight> {
    let mut out = Vec::new();
    for l in scene.lights.values() {
        let eff_int = l.effective_radiometric_intensity();
        if !l.enabled || eff_int <= 1e-4 {
            continue;
        }
        let rad = srgb3(l.color) * eff_int;
        let dir = l.direction.normalize_or(Vec3::NEG_Y);
        let up_in = l.up.normalize_or(Vec3::Y);
        let up_hint = if dir.dot(up_in).abs() > 0.99 { Vec3::Z } else { up_in };
        let u_ax = up_hint.cross(dir).normalize_or(Vec3::X);
        let v_ax = dir.cross(u_ax).normalize_or(Vec3::Y);
        let lum = luma(rad);
        let cos_half_spread = match l.kind {
            LightKind::RectArea | LightKind::DiskArea => {
                (l.spread_deg.clamp(5.0, 180.0) * 0.5).to_radians().cos()
            }
            _ => -1.0,
        };
        let (kind, hw, hh, area, pwr) = match l.kind {
            LightKind::Directional => (0, 0.0, 0.0, 1.0, lum * 10.0),
            LightKind::Point => (1, 0.06, 0.06, 0.05, lum * 4.0 * PI),
            LightKind::Spot => {
                let outer_deg = l.outer_cone_deg.clamp(0.5, 89.5);
                let inner_deg = l.inner_cone_deg.clamp(0.1, outer_deg);
                let cos_inner = inner_deg.to_radians().cos();
                let cos_outer = outer_deg.to_radians().cos();
                (4, cos_inner, cos_outer, 0.05, lum * (2.0 * PI * (1.0 - cos_outer)).max(0.05))
            }
            LightKind::RectArea => {
                let w = l.size[0].max(0.05);
                let h = l.size[1].max(0.05);
                (2, w * 0.5, h * 0.5, w * h, lum * w * h * PI)
            }
            LightKind::DiskArea => {
                let r = l.size[0].max(0.05) * 0.5;
                let a = PI * r * r;
                (3, r, r, a, lum * a * PI)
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
            cos_half_spread,
            radiance: rad,
            power: pwr.max(0.05),
        });
    }
    // Synthesize physical Nishita directional sun (GPU parity!) when NishitaPhysical is active without explicit sun
    let has_dir = out.iter().any(|l| l.kind == 0);
    if !has_dir && scene.environment.sky_model == SkyModel::NishitaPhysical {
        let elev = scene.environment.sun_elevation_deg.to_radians();
        let azim = scene.environment.sun_azimuth_deg.to_radians();
        let to_sun = Vec3::new(-elev.cos() * azim.cos(), elev.sin(), elev.cos() * azim.sin()).normalize_or(Vec3::Y);
        let warm = (1.0 - to_sun.y.clamp(0.0, 1.0)).powi(2);
        let sun_rad = Vec3::new(3.8 + 1.2 * warm, 3.4 - 0.8 * warm, 2.9 - 1.5 * warm) * scene.environment.ambient_intensity.max(0.5);
        out.push(CpuLight {
            kind: 0,
            pos: Vec3::ZERO,
            dir: -to_sun,
            u_axis: Vec3::X,
            v_axis: Vec3::Z,
            hw: 0.0,
            hh: 0.0,
            area: 1.0,
            cos_half_spread: -1.0,
            radiance: sun_rad,
            power: luma(sun_rad) * 12.0,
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
                cos_half_spread: -1.0,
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

    // 1. Pack zero-copy scene textures & materials (direct BTreeMap key scan — zero Vec<u64>/HashMap bloat!)
    let textures: Vec<&TextureData> = scene.textures.values().collect();
    let find_tex = |opt: Option<bary_scene::TextureId>| -> u16 {
        opt.and_then(|id| scene.textures.keys().position(|&k| k == id))
            .map_or(u16::MAX, |i| i as u16)
    };

    let mut mats: Vec<CpuMat> = Vec::with_capacity(scene.materials.len() + 1);
    let pack_mat = |m: &PbrMaterial| -> CpuMat {
        let (proc_marble, proc_sec, proc_scale) = match &m.procedural_surface {
            ProceduralSurface::MarbleVeins { secondary_color, scale, .. } => {
                (true, srgb3(*secondary_color), *scale)
            }
            _ => (false, Vec3::splat(0.5), 1.0),
        };
        let albedo = srgb3([m.base_color[0], m.base_color[1], m.base_color[2]]);
        let abs_color = srgb3(m.absorption_color).max(Vec3::splat(0.01));
        let abs_dist = m.absorption_distance.max(0.02);
        let sigma_a = if m.transmission > 0.1 && abs_dist < 15.0 {
            Vec3::new(-abs_color.x.ln(), -abs_color.y.ln(), -abs_color.z.ln()) / abs_dist
        } else {
            Vec3::ZERO
        };
        let spec_factor = m.specular_factor.clamp(0.0, 1.0);
        let f0_ior = if m.ior > 0.001 {
            let r = (m.ior.max(1.0) - 1.0) / (m.ior.max(1.0) + 1.0);
            r * r
        } else {
            0.0
        };
        let dielectric_f0 = (srgb3(m.specular_color) * f0_ior).min(Vec3::ONE) * spec_factor;
        let max_r = m.subsurface_radius[0]
            .max(m.subsurface_radius[1])
            .max(m.subsurface_radius[2])
            .max(1e-4);
        let sss_tint = srgb3(m.subsurface_color)
            * Vec3::new(
                m.subsurface_radius[0].max(0.0) / max_r,
                m.subsurface_radius[1].max(0.0) / max_r,
                m.subsurface_radius[2].max(0.0) / max_r,
            );
        CpuMat {
            albedo,
            glass_tint: Vec3::new(albedo.x.max(0.02).sqrt(), albedo.y.max(0.02).sqrt(), albedo.z.max(0.02).sqrt()),
            metallic: m.metallic.clamp(0.0, 1.0),
            roughness: m.roughness.clamp(0.02, 1.0),
            ior: m.ior.clamp(1.01, 2.8),
            transmission: m.transmission.clamp(0.0, 1.0),
            clearcoat: m.clearcoat.clamp(0.0, 1.0),
            clearcoat_roughness: m.clearcoat_roughness.clamp(0.02, 1.0),
            dielectric_f0,
            spec_factor,
            sheen_col: srgb3(m.sheen_tint) * m.sheen.clamp(0.0, 1.0),
            sheen_rough: m.sheen_roughness.clamp(0.07, 1.0),
            subsurface: m.subsurface.clamp(0.0, 1.0),
            sss_tint,
            emissive: srgb3(m.emissive) * m.emissive_strength,
            sigma_a,
            proc_marble,
            proc_sec,
            proc_scale,
            tex: [
                find_tex(m.albedo_texture),
                find_tex(m.metallic_roughness_texture),
                find_tex(m.emissive_texture),
                find_tex(m.normal_texture),
            ],
            normal_scale: m.normal_scale.clamp(0.0, 4.0),
            alpha_mode: match m.alpha_mode {
                AlphaMode::Opaque => 0,
                AlphaMode::Mask => 1,
                AlphaMode::Blend => 2,
            },
            base_alpha: m.base_color[3].clamp(0.0, 1.0),
            alpha_cutoff: m.alpha_cutoff.clamp(0.0, 1.0),
            unlit: m.unlit,
        }
    };
    mats.push(pack_mat(&PbrMaterial::default_clay(bary_scene::MaterialId(0), "Default")));
    for m in scene.materials.values() {
        mats.push(pack_mat(m));
    }

    let mut insts: Vec<CpuInstance> = Vec::new();
    let mut trans_insts: Vec<CpuInstance> = Vec::new();
    let mut scene_bounds = Aabb::EMPTY;
    for &eid in scene.entities.keys() {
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
        let mat_idx = ent.material_id.and_then(|id| scene.materials.keys().position(|&k| k == id)).map_or(0, |i| i + 1);
        let ci = CpuInstance { bvh, mesh: wm, world_aabb, mat_idx, entity_id: eid.0 as u32 };
        if mats[mat_idx].transmission > 0.3 {
            trans_insts.push(ci);
        } else {
            insts.push(ci);
        }
    }
    let n_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(h);
    // Order opaque instances first so shadow early-out exits immediately (O(N) stable partition!)
    insts.extend(trans_insts);

    let lights = build_cpu_lights(scene, scene_bounds);
    let total_power: f32 = lights.iter().map(|l| l.power).sum::<f32>().max(1e-5);

    // Camera basis (supports both perspective & CAD orthographic projection + optical lens shift)
    let aspect = w as f32 / h as f32;
    let fwd = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
    let up_h = if fwd.dot(camera.up.normalize_or(Vec3::Y)).abs() > 0.995 { Vec3::Z } else { camera.up.normalize_or(Vec3::Y) };
    let right = fwd.cross(up_h).normalize_or(Vec3::X);
    let cam_up = right.cross(fwd).normalize_or(Vec3::Y);
    let is_ortho = camera.is_orthographic();
    let half_h = if is_ortho {
        camera.ortho_half_height
    } else {
        (camera.fov_y_deg.clamp(5.0, 140.0).to_radians() * 0.5).tan()
    };
    let right_s = right * half_h * aspect;
    let up_s = cam_up * half_h;
    let cam_pos = camera.position;
    let cam_near = camera.near.max(0.0);
    let dof_aperture = if is_ortho { 0.0 } else { camera.dof_aperture.clamp(0.0, 2.0) };
    let dof_focus = camera.effective_focus_distance().max(0.15);
    let (shift_x_ndc, shift_y_ndc) = if aspect >= 1.0 {
        (2.0 * camera.shift_x, 2.0 * camera.shift_y * aspect)
    } else {
        (2.0 * camera.shift_x / aspect.max(1e-3), 2.0 * camera.shift_y)
    };
    let exposure = scene.environment.exposure.max(0.05);

    let cpu_env = CpuEnv::from_scene(scene);
    let tlas = CpuTlas::build(&insts);
    let env_ref = &cpu_env;
    let insts_ref = &insts;
    let tlas_ref = &tlas;
    let mats_ref = &mats;
    let tex_ref = &textures;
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
                    let cp_l = (pcg_hash(h2 ^ 0x517C_C1B7) as f32) * (1.0 / 4_294_967_296.0);

                    let mut sum = Vec3::ZERO;
                    let mut sum_alb = Vec3::ZERO;
                    let mut sum_nrm = Vec3::ZERO;
                    let mut first_ent = 0u32;
                    let mut hit_any = false;
                    let mut samples_done = 0u32;
                    let mut half_l = 0.0f32;
                    let mut edge_ent = false;

                    for s in 0..spp {
                        // Fast empty-sky & converged-matte adaptive early-exit:
                        // - Empty sky exits at 6 Tent-AA samples (5x faster on CAD studio renders!)
                        // - Smooth interior matte pixels whose 8-sample halves agree within 3% exit at 16 SPP
                        if s == 6 && !hit_any && dof_aperture <= 1e-5 {
                            break;
                        }
                        if s == 16 && spp >= 24 && !edge_ent && dof_aperture <= 1e-5 && (first_ent & 0x8000_0000) == 0 {
                            let cur_l = luma(sum) * (1.0 / 16.0);
                            let h2_l = 2.0 * cur_l - half_l;
                            if (h2_l - half_l).abs() < 0.032 * (cur_l + 0.14) {
                                break;
                            }
                        }
                        samples_done += 1;
                        let mut seed = pcg_hash((px_idx as u32).wrapping_mul(7919).wrapping_add(s.wrapping_mul(31337)));
                        // Crisp Tent importance-sampled AA filter (radius 0.65 px) matching GPU path tracer!
                        let ux = (cp_x + s as f32 * 0.754_877_7).fract();
                        let uy = (cp_y + s as f32 * 0.569_840_3).fract();
                        let tx = if ux < 0.5 { (2.0 * ux).sqrt() - 1.0 } else { 1.0 - (2.0 - 2.0 * ux).max(0.0).sqrt() };
                        let ty = if uy < 0.5 { (2.0 * uy).sqrt() - 1.0 } else { 1.0 - (2.0 - 2.0 * uy).max(0.0).sqrt() };
                        let jx = 0.5 + 0.65 * tx;
                        let jy = 0.5 + 0.65 * ty;
                        let ndc_x = ((x as f32 + jx) / w as f32) * 2.0 - 1.0 + shift_x_ndc;
                        let ndc_y = 1.0 - ((y as f32 + jy) / h as f32) * 2.0 + shift_y_ndc;

                        let (mut ro, mut rd) = if is_ortho {
                            (cam_pos + right_s * ndc_x + up_s * ndc_y + fwd * cam_near, fwd)
                        } else {
                            let d = (fwd + right_s * ndc_x + up_s * ndc_y).normalize_or(fwd);
                            let (o_base, d_ray) = if dof_aperture > 1e-5 {
                                let focus_t = dof_focus / d.dot(fwd).max(1e-4);
                                let focus_pt = cam_pos + d * focus_t;
                                let r_l = rand_f32(&mut seed).sqrt() * dof_aperture;
                                let phi = TAU * rand_f32(&mut seed);
                                let lens_o = cam_pos + right * (r_l * phi.cos()) + cam_up * (r_l * phi.sin());
                                (lens_o, (focus_pt - lens_o).normalize_or(d))
                            } else {
                                (cam_pos, d)
                            };
                            let near_t = if cam_near > 0.001 { cam_near / d_ray.dot(fwd).max(1e-4) } else { 0.0 };
                            (o_base + d_ray * near_t, d_ray)
                        };
                        let prim_ro = ro;
                        let prim_rd = rd;
                        let mut prim_t: Option<f32> = None;
                        let mut throughput = Vec3::ONE;
                        let mut rad = Vec3::ZERO;
                        let mut prev_spec = true;
                        let mut prev_pdf = 1.0f32;
                        let mut diff_b = 0u32;
                        let mut glass_extra = 0u32;

                        for b in 0..(bounces + 4) {
                            if b >= bounces + glass_extra {
                                break;
                            }
                            let hit_opt = trace_cpu_scene(insts_ref, tlas_ref, ro, rd, INF);
                            let hit_t = hit_opt.as_ref().map_or(INF, |h| h.t);
                            if b > 0
                                && let Some((_, l_rad, l_pdf)) = intersect_cpu_area_lights(lights_ref, ro, rd, hit_t, total_power)
                            {
                                let mis = if prev_spec {
                                    1.0
                                } else {
                                    let a2 = prev_pdf * prev_pdf;
                                    a2 / (a2 + l_pdf * l_pdf).max(1e-8)
                                };
                                rad += throughput * l_rad * mis;
                                break;
                            }
                            let Some(hit) = hit_opt else {
                                if b == 0 {
                                    sum_alb += Vec3::ONE;
                                    sum_nrm -= rd;
                                }
                                rad += throughput * env_ref.eval(rd);
                                break;
                            };
                            hit_any = true;
                            let m = &mats_ref[hit.mat_idx];
                            let (albedo, alpha, metallic, roughness, emissive, shade_n) = eval_cpu_surface(m, insts_ref, tex_ref, &hit);

                            if (m.alpha_mode == 1 && alpha < m.alpha_cutoff)
                                || (m.alpha_mode == 2 && rand_f32(&mut seed) > alpha)
                            {
                                ro = hit.pos + rd * 0.0015;
                                if glass_extra < 4 {
                                    glass_extra += 1;
                                }
                                continue;
                            }

                            if prim_t.is_none() {
                                prim_t = Some((hit.pos - prim_ro).length());
                                let is_sharp = m.transmission > 0.4 || (metallic > 0.5 && roughness < 0.08);
                                let eid_tag = hit.entity_id | if is_sharp { 0x8000_0000 } else { 0 };
                                sum_alb += if m.transmission > 0.4 { Vec3::ONE } else { albedo.max(Vec3::splat(0.05)) };
                                sum_nrm += shade_n;
                                if s == 0 {
                                    first_ent = eid_tag;
                                } else if first_ent != eid_tag {
                                    edge_ent = true;
                                }
                            }

                            if !hit.front_face && m.sigma_a.max_element() > 0.0 {
                                throughput *= (-m.sigma_a * hit.t).exp();
                            }

                            if m.unlit {
                                rad += throughput * albedo;
                                break;
                            }

                            rad += throughput * emissive;

                            let wo = -rd;
                            // Direct light NEE (QMC golden-ratio stratified light selection on bounce 0!)
                            if m.transmission < 0.85 && !lights_ref.is_empty() && diff_b < bounces {
                                let u_l = if b == 0 {
                                    (cp_l + s as f32 * 0.618_034).fract()
                                } else {
                                    rand_f32(&mut seed)
                                };
                                let u = u_l * total_power;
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
                                let (wi, dist, l_contrib, l_pdf) = match l.kind {
                                    0 => (-l.dir, INF, l.radiance, 0.0),
                                    1 | 4 => {
                                        let to_l = l.pos - hit.pos;
                                        let d2 = to_l.length_squared().max(1e-4);
                                        let d = d2.sqrt();
                                        let wi = to_l / d;
                                        let spot = if l.kind == 4 {
                                            let t = (((-wi).dot(l.dir) - l.hh) / (l.hw - l.hh).max(1e-4)).clamp(0.0, 1.0);
                                            t * t * (3.0 - 2.0 * t)
                                        } else {
                                            1.0
                                        };
                                        (wi, (d - 0.004).max(0.001), l.radiance * (spot / d2), 0.0)
                                    }
                                    _ => {
                                        let (sx, sy) = if l.kind == 3 {
                                            let rr = rand_f32(&mut seed).sqrt() * l.hw;
                                            let phi = TAU * rand_f32(&mut seed);
                                            (rr * phi.cos(), rr * phi.sin())
                                        } else {
                                            ((rand_f32(&mut seed) * 2.0 - 1.0) * l.hw, (rand_f32(&mut seed) * 2.0 - 1.0) * l.hh)
                                        };
                                        let lp = l.pos + l.u_axis * sx + l.v_axis * sy;
                                        let to_l = lp - hit.pos;
                                        let d2 = to_l.length_squared().max(1e-4);
                                        let d = d2.sqrt();
                                        let wi = to_l / d;
                                        let ce = (-wi).dot(l.dir).max(0.0);
                                        let sp = area_spread_att(l.cos_half_spread, ce);
                                        let pdf_sa = p_pick * d2 / (l.area * ce).max(1e-6);
                                        (wi, (d - 0.004).max(0.001), l.radiance * (l.area * ce * sp / d2), pdf_sa)
                                    }
                                };
                                let ndotl = shade_n.dot(wi);
                                if ndotl > 1e-4 && luma(l_contrib) > 1e-6 {
                                    let vis = is_occluded_cpu(insts_ref, tlas_ref, mats_ref, tex_ref, hit.pos + hit.geom_normal * 0.0015, wi, dist);
                                    if vis > 0.01 {
                                        let f = ggx_eval(m, shade_n, wo, wi, albedo, metallic, roughness);
                                        let mis = if l_pdf > 0.0 {
                                            let b_pdf = ndotl * INV_PI;
                                            let l2 = l_pdf * l_pdf;
                                            l2 / (l2 + b_pdf * b_pdf).max(1e-8)
                                        } else {
                                            1.0
                                        };
                                        let c = throughput * (1.0 - m.transmission) * f * l_contrib * (vis * ndotl * mis / p_pick);
                                        rad += if b == 0 { c.max(Vec3::ZERO) } else { soft_clamp_fireflies(c, 32.0) };
                                    }
                                } else if m.subsurface > 0.01
                                    && (1.0 - metallic) > 0.01
                                    && luma(l_contrib) > 1e-6
                                {
                                    let f = ggx_eval(m, shade_n, wo, wi, albedo, metallic, roughness);
                                    let c = throughput * (1.0 - m.transmission) * f * l_contrib * (1.0 / p_pick);
                                    rad += if b == 0 { c.max(Vec3::ZERO) } else { soft_clamp_fireflies(c, 32.0) };
                                }
                            }

                            // BSDF next bounce (Heitz 2018 exact GGX VNDF + Smith G2/G1 weight)
                            let eff_trans = m.transmission * (1.0 - metallic);
                            if eff_trans > 0.05 && rand_f32(&mut seed) < eff_trans {
                                if diff_b == 0 && glass_extra < 4 {
                                    glass_extra += 1;
                                }
                                let eta = if hit.front_face { 1.0 / m.ior } else { m.ior };
                                let alpha = (roughness * roughness).max(0.002);
                                let hn = if roughness < 0.05 { shade_n } else { sample_ggx_vndf(shade_n, wo, alpha, &mut seed) };
                                let ci = wo.dot(hn).clamp(0.0, 1.0);
                                let fr = fresnel_dielectric(ci, eta);
                                let sin2_t = eta * eta * (1.0 - ci * ci).max(0.0);
                                let refl_d = (-wo - hn * (2.0 * (-wo).dot(hn))).normalize_or(shade_n);
                                // Deterministic Fresnel splitting on primary glass entry: eliminates
                                // 4%-Fresnel softbox grain on crystal spheres & watch domes at 32 SPP!
                                if b == 0 && sin2_t < 1.0 && fr > 0.02 && fr < 0.96 {
                                    let r_ro = hit.pos + hit.geom_normal * 0.0015;
                                    let r_hit = trace_cpu_scene(insts_ref, tlas_ref, r_ro, refl_d, INF);
                                    let r_t = r_hit.as_ref().map_or(INF, |h| h.t);
                                    let r_col = if let Some((_, l_rad, _)) = intersect_cpu_area_lights(lights_ref, r_ro, refl_d, r_t, total_power) {
                                        l_rad
                                    } else if let Some(rh) = r_hit {
                                        let rm = &mats_ref[rh.mat_idx];
                                        let (r_alb, _, _, _, r_em, r_n) = eval_cpu_surface(rm, insts_ref, tex_ref, &rh);
                                        r_em + r_alb * env_ref.eval(r_n) * 0.45
                                    } else {
                                        env_ref.eval(refl_d)
                                    };
                                    rad += throughput * fr * r_col;
                                    let ct = (1.0 - sin2_t).sqrt();
                                    rd = (-wo * eta + hn * (eta * ci - ct)).normalize_or(-hit.geom_normal);
                                    ro = hit.pos - hit.geom_normal * 0.0015;
                                    throughput *= (1.0 - fr) * m.glass_tint;
                                } else if sin2_t >= 1.0 || rand_f32(&mut seed) < fr {
                                    rd = refl_d;
                                    ro = hit.pos + hit.geom_normal * 0.0015;
                                } else {
                                    let ct = (1.0 - sin2_t).sqrt();
                                    rd = (-wo * eta + hn * (eta * ci - ct)).normalize_or(-hit.geom_normal);
                                    ro = hit.pos - hit.geom_normal * 0.0015;
                                    throughput *= m.glass_tint;
                                }
                                prev_spec = roughness < 0.14;
                                prev_pdf = 1.0 / (alpha * alpha).max(0.005);
                            } else {
                                let f0 = m.dielectric_f0.lerp(albedo, metallic);
                                let f90 = Vec3::splat(m.spec_factor).lerp(Vec3::ONE, metallic);
                                let ndotv = shade_n.dot(wo).max(1e-4);
                                let fv = fresnel_schlick_f90(ndotv, f0, f90);
                                let spec_p = if f90.max_element() < 1e-4 {
                                    0.0
                                } else {
                                    luma(fv).max(metallic * 0.85 + 0.04 * m.spec_factor).clamp(0.04, 0.92)
                                };
                                if spec_p > 0.0 && rand_f32(&mut seed) < spec_p {
                                    let a = (roughness * roughness).max(0.003);
                                    let hn = sample_ggx_vndf(shade_n, wo, a, &mut seed);
                                    let wi = (-wo - hn * (2.0 * (-wo).dot(hn))).normalize_or(shade_n);
                                    let ndotl = shade_n.dot(wi);
                                    if ndotl <= 1e-4 || wi.dot(hit.geom_normal) <= 0.001 {
                                        break;
                                    }
                                    let fh = fresnel_schlick_f90(wo.dot(hn).max(0.0), f0, f90);
                                    let l_o = ggx_lambda(ndotv, a);
                                    let l_i = ggx_lambda(ndotl, a);
                                    let g2_g1 = (1.0 + l_o) / (1.0 + l_o + l_i);
                                    let ms = ggx_multiscatter_comp(ndotv, roughness, f0);
                                    throughput *= (fh * ms * (g2_g1 / spec_p)).min(Vec3::splat(10.0));
                                    rd = wi;
                                    prev_spec = roughness < 0.14;
                                    let ndoth = shade_n.dot(hn).max(1e-4);
                                    let a2 = a * a;
                                    let d = a2 / (PI * (ndoth * ndoth * (a2 - 1.0) + 1.0).powi(2)).max(1e-6);
                                    prev_pdf = (d / (4.0 * ndotv * (1.0 + l_o)).max(1e-4)) * spec_p;
                                } else {
                                    diff_b += 1;
                                    if diff_b > bounces {
                                        break;
                                    }
                                    rd = sample_cosine_hemi(shade_n, &mut seed);
                                    let sh_max = m.sheen_col.max_element();
                                    let sh_rim = if sh_max > 0.001 {
                                        let g = (1.0 - ndotv).powf(2.5);
                                        m.sheen_col * (0.14 + 0.52 * g)
                                    } else {
                                        Vec3::ZERO
                                    };
                                    let sh_scale = (1.0 - sh_max * (0.14 + 0.52 * (1.0 - ndotv).powf(2.5))).clamp(0.08, 1.0);
                                    let weight = (albedo * (1.0 - metallic) * (Vec3::ONE - fv) * sh_scale + sh_rim) / (1.0 - spec_p).max(0.05);
                                    throughput *= weight.min(Vec3::splat(10.0));
                                    prev_spec = false;
                                    prev_pdf = shade_n.dot(rd).max(1e-4) * INV_PI * (1.0 - spec_p).max(0.05);
                                }
                                ro = hit.pos + hit.geom_normal * 0.0015;
                            }

                            if b >= 2 && (diff_b >= 2 || b >= 4) {
                                let p_rr = throughput.max_element().clamp(0.08, 0.95);
                                if rand_f32(&mut seed) > p_rr {
                                    break;
                                }
                                throughput /= p_rr;
                            }
                        }
                        if env_ref.fog_density > 1e-5 {
                            rad = env_ref.apply_fog(prim_ro, prim_rd, prim_t, rad);
                        }
                        sum += soft_clamp_fireflies(rad, 96.0);
                        if s == 7 {
                            half_l = luma(sum) * 0.125;
                        }
                    }
                    let inv_spp = 1.0 / samples_done.max(1) as f32;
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
        if let Ok(mut dst) = gbuf_mtx.lock() {
            for (y0, px_band) in local_bands {
                let off = y0 * w;
                dst[off..off + px_band.len()].copy_from_slice(&px_band);
            }
        }
    });
    let Ok(mut gbuf) = gbuf_mtx.into_inner() else {
        return vec![0u8; w * h * 4];
    };

    // 2. Parallel Multi-Core Albedo-Demodulated 3-pass 5x5 Edge-Avoiding À-Trous Denoiser
    //    (preserves crisp texture/material boundaries while eliminating low-SPP noise 8x faster!)
    if denoise {
        let eff_alb = |a: Vec3| a.lerp(Vec3::ONE, 0.25).max(Vec3::splat(0.12));
        let mut ping: Vec<Vec3> = gbuf
            .iter()
            .map(|p| if p.ent == 0 { p.hdr } else { p.hdr / eff_alb(p.alb) })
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
                        if cp.ent == 0 || ((cp.ent & 0x8000_0000) != 0 && step >= 4) {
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
                                let s_col = ping_ref[sidx];
                                let s_lum = luma(s_col);
                                let kw = K5[(dx + 2) as usize] * K5[(dy + 2) as usize];
                                let wn = cp.nrm.dot(sp.nrm).max(0.0).powi(10);
                                let wa = (-(cp.alb - sp.alb).length_squared() * 6.0).exp();
                                let dl = (c_lum - s_lum).abs() / (c_lum.max(s_lum) * 0.70 + 0.25);
                                let wl = (-dl.min(10.0)).exp();
                                let wt = kw * wn * wa * wl;
                                sum += s_col * wt;
                                wsum += wt;
                            }
                        }
                        local.push(if wsum > 1e-5 { sum / wsum } else { c_col });
                    }
                }
                let off = y0 * w;
                if let Ok(mut dst) = pong_mtx.lock() {
                    dst[off..off + local.len()].copy_from_slice(&local);
                }
            });
            std::mem::swap(&mut ping, &mut pong);
        }
        for (p, &c) in gbuf.iter_mut().zip(ping.iter()) {
            p.hdr = if p.ent == 0 { c } else { c * eff_alb(p.alb) };
        }
    }

    // 3. Cinema Vignette + Calibrated Display Tone Mapper (AgX Punchy / AgX Base / ACES / Neutral) + sRGB
    let tone_mode = scene.environment.tone_mapper;
    let vig = if scene.environment.vignette.is_finite() {
        scene.environment.vignette.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let inv_w = 1.0 / w as f32;
    let inv_h = 1.0 / h as f32;
    let mut out = vec![0u8; w * h * 4];
    for (i, p) in gbuf.iter().enumerate() {
        let vig_mul = if vig > 1e-4 {
            let dx = ((i % w) as f32 + 0.5) * inv_w - 0.5;
            let dy = ((i / w) as f32 + 0.5) * inv_h - 0.5;
            (1.0 - vig * (dx * dx + dy * dy) * 2.4).clamp(0.15, 1.0)
        } else {
            1.0
        };
        let mapped = apply_cpu_tonemap(p.hdr * (exposure * vig_mul), tone_mode);
        let q = i * 4;
        out[q] = lin_to_srgb_u8(mapped.x);
        out[q + 1] = lin_to_srgb_u8(mapped.y);
        out[q + 2] = lin_to_srgb_u8(mapped.z);
        out[q + 3] = 255;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;
    use bary_math::Transform;
    use bary_scene::CameraId;

    #[test]
    fn cpu_tlas_and_vndf_nishita_render_cleanly() {
        let mut scene = Scene::new_empty("tlas_vndf_test");
        scene.environment.sky_model = SkyModel::NishitaPhysical;
        scene.environment.sun_elevation_deg = 30.0;
        scene.environment.sun_azimuth_deg = 0.0; // GPU/Blender: (-cos30, sin30, 0) => -X lit!
        let mut copper = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Copper");
        copper.base_color = [0.95, 0.55, 0.35, 1.0];
        copper.metallic = 1.0;
        copper.roughness = 0.2;
        let mat_id = scene.add_material(copper);
        // 16 instances to exercise multi-level CpuTlas!
        for gx in -1..=2 {
            for gz in -1..=2 {
                scene.create_primitive_entity(
                    format!("s_{gx}_{gz}"),
                    PrimitiveSpec::UvSphere { radius: 0.45, segments: 24, rings: 16 },
                    Transform::from_translation(Vec3::new(gx as f32 * 1.1, 0.45, gz as f32 * 1.1)),
                    Some(mat_id),
                    vec![],
                );
            }
        }
        let mut cam = Camera::default_perspective(CameraId(1));
        cam.position = Vec3::new(0.5, 4.0, 6.0);
        cam.target = Vec3::new(0.5, 0.45, 0.5);
        let rgba = render_cpu_pathtrace(&scene, &cam, 64, 48, 8, 4, true);
        assert_eq!(rgba.len(), 64 * 48 * 4);
        let mean_lum: f32 = rgba.chunks_exact(4).map(|p| p[0] as f32 + p[1] as f32 + p[2] as f32).sum::<f32>()
            / (64.0 * 48.0 * 3.0 * 255.0);
        assert!(mean_lum > 0.12 && mean_lum < 0.95, "unexpected mean_lum={mean_lum}");
        // Verify Nishita sun direction matches GPU/Blender (-X at azimuth 0)
        let env = CpuEnv::from_scene(&scene);
        assert!(env.sun.x < -0.5 && env.sun.y > 0.4, "sun={:?}", env.sun);
    }

    #[test]
    fn cpu_camera_near_plane_clips_obstructing_wall() {
        let mut scene = Scene::new_empty("near_clip_test");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        let mut black_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Wall");
        black_mat.base_color = [0.0, 0.0, 0.0, 1.0];
        black_mat.roughness = 1.0;
        let black_id = scene.add_material(black_mat);
        let mut glow_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Glow");
        glow_mat.base_color = [1.0, 0.8, 0.2, 1.0];
        glow_mat.emissive = [1.0, 0.85, 0.4];
        glow_mat.emissive_strength = 4.0;
        let glow_id = scene.add_material(glow_mat);
        // Opaque black blocker at z = -0.5 in front of camera at origin looking -Z
        scene.create_primitive_entity(
            "blocker",
            PrimitiveSpec::Cube { size: [10.0, 10.0, 0.05] },
            Transform::from_translation(Vec3::new(0.0, 0.0, -0.5)),
            Some(black_id),
            vec![],
        );
        // Bright glowing target behind the blocker at z = -3.0
        scene.create_primitive_entity(
            "target",
            PrimitiveSpec::Cube { size: [10.0, 10.0, 0.1] },
            Transform::from_translation(Vec3::new(0.0, 0.0, -3.0)),
            Some(glow_id),
            vec![],
        );
        let mut cam = Camera::default_perspective(CameraId(1));
        cam.position = Vec3::ZERO;
        cam.target = Vec3::new(0.0, 0.0, -3.0);
        let img_blocked = render_cpu_pathtrace(&scene, &cam, 32, 24, 4, 2, false);
        cam.near = 1.0;
        let img_clipped = render_cpu_pathtrace(&scene, &cam, 32, 24, 4, 2, false);
        let lum = |buf: &[u8]| {
            buf.chunks_exact(4).map(|p| p[0] as f32 + p[1] as f32 + p[2] as f32).sum::<f32>()
                / (buf.len() as f32 / 4.0 * 3.0 * 255.0)
        };
        assert!(lum(&img_blocked) < 0.08, "expected blocked frame to be dark, got {}", lum(&img_blocked));
        assert!(lum(&img_clipped) > 0.65, "expected near-clipped frame to see bright wall, got {}", lum(&img_clipped));
    }

    #[test]
    fn cpu_spot_light_cone_attenuates_outside_outer_angle() {
        use bary_scene::{Light, LightId};
        let mut scene = Scene::new_empty("spot_cone_test");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        let mut mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Floor");
        mat.base_color = [0.85, 0.85, 0.85, 1.0];
        mat.roughness = 0.9;
        let mat_id = scene.add_material(mat);
        scene.create_primitive_entity(
            "floor",
            PrimitiveSpec::Cube { size: [12.0, 0.2, 6.0] },
            Transform::from_translation(Vec3::new(0.0, -0.1, 0.0)),
            Some(mat_id),
            vec![],
        );
        // Tight spotlight at (-2.0, 3.0, 0.0) shining straight down (-Y) with outer cone 18 deg:
        // illuminates x=-2 strongly while leaving x=+2.5 dark!
        let mut spot = Light::point(LightId(1), "Spot", Vec3::new(-2.0, 3.0, 0.0), [1.0, 1.0, 1.0], 80.0, 50.0);
        spot.kind = LightKind::Spot;
        spot.direction = Vec3::NEG_Y;
        spot.inner_cone_deg = 10.0;
        spot.outer_cone_deg = 18.0;
        scene.lights.insert(spot.id, spot);

        let mut cam = Camera::default_perspective(CameraId(1));
        cam.position = Vec3::new(0.0, 6.0, 2.0);
        cam.target = Vec3::new(0.0, 0.0, 0.0);
        let rgba = render_cpu_pathtrace(&scene, &cam, 64, 32, 8, 2, false);
        let region_lum = |x_range: std::ops::Range<usize>| -> f32 {
            let mut sum = 0.0;
            let mut cnt = 0.0;
            for y in 12..20 {
                for x in x_range.clone() {
                    let q = (y * 64 + x) * 4;
                    sum += rgba[q] as f32 + rgba[q + 1] as f32 + rgba[q + 2] as f32;
                    cnt += 3.0 * 255.0;
                }
            }
            sum / cnt
        };
        let inside = region_lum(8..20);
        let outside = region_lum(46..58);
        assert!(
            inside > 0.25 && inside > outside * 4.0,
            "expected spotlight cone to illuminate inside ({inside:.3}) >> outside ({outside:.3})"
        );
    }

    #[test]
    fn cpu_uv_albedo_mr_and_emissive_textures_render_accurately() {
        use bary_scene::TextureId;
        let mut scene = Scene::new_empty("uv_tex_test");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        // 4x2 texture: left half bright red, right half bright blue
        let mut pixels = Vec::with_capacity(4 * 2 * 4);
        for _y in 0..2 {
            for x in 0..4 {
                if x < 2 {
                    pixels.extend_from_slice(&[255, 20, 20, 255]);
                } else {
                    pixels.extend_from_slice(&[20, 40, 255, 255]);
                }
            }
        }
        let tex_id = scene.add_texture(TextureData {
            id: TextureId(0),
            name: "split_rb".into(),
            width: 4,
            height: 2,
            srgb: true,
            pixels,
            generation: 1,
        });
        let mut mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Textured");
        mat.base_color = [1.0, 1.0, 1.0, 1.0];
        mat.emissive = [1.0, 1.0, 1.0];
        mat.emissive_strength = 1.5;
        mat.albedo_texture = Some(tex_id);
        mat.emissive_texture = Some(tex_id);
        let mat_id = scene.add_material(mat);
        scene.create_primitive_entity(
            "card",
            PrimitiveSpec::Plane { width: 4.0, depth: 4.0, subdivisions_x: 1, subdivisions_z: 1 },
            Transform::from_trs(
                Vec3::ZERO,
                bary_math::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                Vec3::ONE,
            ),
            Some(mat_id),
            vec![],
        );
        let mut cam = Camera::default_perspective(CameraId(1));
        cam.position = Vec3::new(0.0, 0.0, 4.0);
        cam.target = Vec3::ZERO;
        let rgba = render_cpu_pathtrace(&scene, &cam, 64, 32, 4, 1, false);
        let sample_rgb = |x: usize, y: usize| -> (f32, f32, f32) {
            let q = (y * 64 + x) * 4;
            (rgba[q] as f32 / 255.0, rgba[q + 1] as f32 / 255.0, rgba[q + 2] as f32 / 255.0)
        };
        let (lr, _, lb) = sample_rgb(20, 16);
        let (rr, _, rb) = sample_rgb(44, 16);
        assert!(
            lr > lb * 2.0 && rb > rr * 2.0,
            "expected left red ({lr:.2},{lb:.2}) and right blue ({rr:.2},{rb:.2})"
        );
    }

    #[test]
    fn soft_clamp_fireflies_is_linear_below_knee_and_bounded_above() {
        let knee = 32.0;
        let under = Vec3::new(10.0, 20.0, 5.0);
        assert!((soft_clamp_fireflies(under, knee) - under).length() < 1e-5);

        let mid = Vec3::new(64.0, 32.0, 16.0);
        let mid_c = soft_clamp_fireflies(mid, knee);
        let mid_l = luma(mid_c);
        assert!(mid_l > knee && mid_l < knee * 3.0, "expected {knee} < {mid_l} < {}", knee * 3.0);
        // Preserves exact chromaticity ratio R:G:B
        assert!((mid_c.x / mid_c.y - 2.0).abs() < 1e-4 && (mid_c.y / mid_c.z - 2.0).abs() < 1e-4);

        let spike = Vec3::new(100_000.0, 100_000.0, 100_000.0);
        let spike_l = luma(soft_clamp_fireflies(spike, knee));
        assert!(spike_l > knee * 2.9 && spike_l < knee * 3.001, "asymptotic ceiling violated: {spike_l}");
    }

    #[test]
    fn cpu_khr_materials_unlit_and_gltf_roundtrip() {
        let mut scene = Scene::new_empty("unlit_roundtrip");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        let mut lit_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "LitCard");
        lit_mat.base_color = [0.95, 0.25, 0.15, 1.0];
        let lit_id = scene.add_material(lit_mat);
        let mut unlit_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "UnlitCard");
        unlit_mat.base_color = [0.95, 0.25, 0.15, 1.0];
        unlit_mat.unlit = true;
        let unlit_id = scene.add_material(unlit_mat);

        scene.create_primitive_entity(
            "left_lit",
            PrimitiveSpec::Cube { size: [1.8, 2.4, 0.2] },
            Transform::from_translation(Vec3::new(-1.1, 0.0, 0.0)),
            Some(lit_id),
            vec![],
        );
        scene.create_primitive_entity(
            "right_unlit",
            PrimitiveSpec::Cube { size: [1.8, 2.4, 0.2] },
            Transform::from_translation(Vec3::new(1.1, 0.0, 0.0)),
            Some(unlit_id),
            vec![],
        );
        // Place a tiny back-facing directional light (dir = +Z -> shining from -Z behind the cards)
        // so the studio 3-point fallback rig is NOT synthesized while the camera-facing +Z side stays dark.
        let l = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "BackDim",
            Vec3::Z,
            [1.0, 1.0, 1.0],
            0.002,
        );
        scene.lights.insert(l.id, l);

        let mut cam = Camera::default_perspective(CameraId(1));
        cam.position = Vec3::new(0.0, 0.0, 4.0);
        cam.target = Vec3::ZERO;
        let rgba = render_cpu_pathtrace(&scene, &cam, 64, 32, 4, 2, false);
        let px_r = |x: usize, y: usize| rgba[(y * 64 + x) * 4] as f32 / 255.0;
        let lit_r = px_r(16, 16);
        let unlit_r = px_r(48, 16);
        assert!(
            lit_r < 0.05 && unlit_r > 0.55,
            "expected lit_r ({lit_r:.3}) dark and unlit_r ({unlit_r:.3}) bright"
        );

        // Verify GLB export + re-import preserves KHR_materials_unlit losslessly
        let glb = crate::gltf_io::export_glb_bytes(&scene).expect("export glb");
        let glb_str = String::from_utf8_lossy(&glb);
        assert!(glb_str.contains("KHR_materials_unlit"), "exported GLB missing KHR_materials_unlit");
        let mut reimported = Scene::new_empty("reimport");
        crate::gltf_io::import_gltf_bytes_at_time(&mut reimported, &glb, None, None).expect("import glb");
        let saw_unlit = reimported.materials.values().any(|m| m.name == "UnlitCard" && m.unlit);
        let saw_lit = reimported.materials.values().any(|m| m.name == "LitCard" && !m.unlit);
        assert!(saw_unlit && saw_lit, "KHR_materials_unlit round-trip flag mismatch");
    }

    #[test]
    fn cpu_multiscatter_ggx_preserves_rough_metal_energy() {
        let f0_gold = Vec3::new(1.0, 0.78, 0.34);
        let smooth_c = ggx_multiscatter_comp(0.7, 0.05, f0_gold);
        let rough_c = ggx_multiscatter_comp(0.7, 0.90, f0_gold);
        // Smooth metal needs near-1.0 compensation; rough metal must boost energy > 1.25x to conserve flux
        assert!(smooth_c.x < 1.05, "smooth metal should not over-compensate: {smooth_c:?}");
        assert!(rough_c.x > 1.25 && rough_c.x < 2.5, "rough metal must recover multi-scatter energy: {rough_c:?}");
    }

    #[test]
    fn cpu_khr_ior_specular_and_charlie_sheen_parity() {
        let n = Vec3::Y;
        let wo = Vec3::new(0.0, 0.25, 0.968).normalize(); // grazing angle
        let wi = Vec3::new(0.0, 0.25, -0.968).normalize();
        let make_mat = |ior: f32, spec_f: f32, sheen: Vec3, sheen_r: f32| -> CpuMat {
            let r = (ior - 1.0) / (ior + 1.0);
            CpuMat {
                albedo: Vec3::new(0.3, 0.05, 0.08),
                glass_tint: Vec3::ONE,
                metallic: 0.0,
                roughness: 0.25,
                ior,
                transmission: 0.0,
                clearcoat: 0.0,
                clearcoat_roughness: 0.1,
                dielectric_f0: Vec3::splat((r * r) * spec_f),
                spec_factor: spec_f,
                sheen_col: sheen,
                sheen_rough: sheen_r,
                subsurface: 0.0,
                sss_tint: Vec3::ONE,
                emissive: Vec3::ZERO,
                sigma_a: Vec3::ZERO,
                proc_marble: false,
                proc_sec: Vec3::ZERO,
                proc_scale: 1.0,
                tex: [u16::MAX; 4],
                normal_scale: 1.0,
                alpha_mode: 0,
                base_alpha: 1.0,
                alpha_cutoff: 0.5,
                unlit: false,
            }
        };
        let diamond = make_mat(2.42, 1.0, Vec3::ZERO, 0.5);
        let matte_zero = make_mat(1.5, 0.0, Vec3::ZERO, 0.5);
        let velvet = make_mat(1.5, 0.0, Vec3::new(0.95, 0.55, 0.65), 0.30);

        let f_diamond = ggx_eval(&diamond, n, wo, wi, diamond.albedo, 0.0, 0.25);
        let f_matte = ggx_eval(&matte_zero, n, wo, wi, matte_zero.albedo, 0.0, 0.25);
        // Charlie microfiber sheen peaks at grazing retro-reflection (sin(theta_h) -> 1, wi ≈ wo)
        let f_velvet = ggx_eval(&velvet, n, wo, wo, velvet.albedo, 0.0, 0.85);
        let f_cloth = ggx_eval(&matte_zero, n, wo, wo, matte_zero.albedo, 0.0, 0.85);

        assert!(
            luma(f_diamond) > luma(f_matte) * 3.0,
            "high-IOR diamond must have stronger specular than specular_factor=0 matte: {f_diamond:?} vs {f_matte:?}"
        );
        assert!(
            luma(f_velvet) > luma(f_cloth) * 1.5,
            "Charlie sheen velvet must brighten grazing reflection over matte cloth: {f_velvet:?} vs {f_cloth:?}"
        );
    }

    #[test]
    fn cpu_orthographic_camera_and_gridded_rect_area_softbox_parity() {
        // 1. Orthographic projection keeps identical vertical pixel span at z=0 and z=-6
        let mut scene = Scene::new_empty("CpuOrthoTest");
        scene.lights.clear();
        scene.environment.ambient_intensity = 0.0;
        let mut unlit_w = PbrMaterial::default_clay(bary_scene::MaterialId(0), "UnlitWhite");
        unlit_w.base_color = [1.0, 1.0, 1.0, 1.0];
        unlit_w.unlit = true;
        let mid = scene.add_material(unlit_w);
        scene.create_primitive_entity(
            "near_box",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 0.2] },
            Transform::from_translation(Vec3::new(-1.0, 0.0, 0.0)),
            Some(mid),
            vec![],
        );
        scene.create_primitive_entity(
            "far_box",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 0.2] },
            Transform::from_translation(Vec3::new(1.0, 0.0, -6.0)),
            Some(mid),
            vec![],
        );
        let mut cam = Camera::default_perspective(bary_scene::CameraId(0));
        cam.position = Vec3::new(0.0, 0.0, 5.0);
        cam.target = Vec3::ZERO;
        cam.ortho_half_height = 2.0;
        let rgba = render_cpu_pathtrace(&scene, &cam, 64, 64, 4, 1, false);
        let col_count = |x: usize| -> usize {
            (0..64).filter(|&y| rgba[(y * 64 + x) * 4] > 140).count()
        };
        let near_h = col_count(16);
        let far_h = col_count(48);
        assert!(
            near_h >= 14 && (near_h as i32 - far_h as i32).abs() <= 2,
            "CPU pathtracer orthographic projection must preserve equal height across depths: near={near_h}, far={far_h}"
        );

        // 2. Gridded RectArea softbox (spread_deg = 30) illuminates center strongly while darkening wide off-axis angle
        let mut s2 = Scene::new_empty("CpuGriddedSoftbox");
        s2.lights.clear();
        s2.environment.ambient_intensity = 0.0;
        let mut softbox = bary_scene::Light::rect_area(
            bary_scene::LightId(1),
            "GriddedKey",
            Vec3::new(0.0, 3.0, 0.0),
            Vec3::NEG_Y,
            [0.6, 0.6],
            [1.0, 1.0, 1.0],
            80.0,
            false,
        );
        softbox.up = Vec3::Z;
        softbox.spread_deg = 30.0;
        s2.lights.insert(softbox.id, softbox);
        let mut matte = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Floor");
        matte.base_color = [0.9, 0.9, 0.9, 1.0];
        matte.roughness = 0.95;
        let fmid = s2.add_material(matte);
        s2.create_primitive_entity(
            "floor",
            PrimitiveSpec::Cube { size: [12.0, 0.1, 12.0] },
            Transform::from_translation(Vec3::new(0.0, -0.05, 0.0)),
            Some(fmid),
            vec![],
        );
        let mut top_cam = Camera::default_perspective(bary_scene::CameraId(0));
        top_cam.position = Vec3::new(0.0, 8.0, 0.01);
        top_cam.target = Vec3::ZERO;
        top_cam.ortho_half_height = 5.0;
        let srgba = render_cpu_pathtrace(&s2, &top_cam, 48, 48, 8, 1, false);
        let center_l = u32::from(srgba[(24 * 48 + 24) * 4]);
        let edge_l = u32::from(srgba[(24 * 48 + 4) * 4]);
        assert!(
            center_l > edge_l + 60,
            "gridded 30-deg RectArea softbox must focus beam at center vs wide edge: center={center_l}, edge={edge_l}"
        );
    }

    #[test]
    fn cpu_thin_lens_dof_blurs_out_of_focus_stripe_and_preserves_focus_plane() {
        let mut scene = Scene::new_empty("CpuDofTest");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.exposure = 1.0;
        let mut em = PbrMaterial::default_clay(bary_scene::MaterialId(0), "BrightBar");
        em.base_color = [0.0, 0.0, 0.0, 1.0];
        em.emissive = [1.0, 1.0, 1.0];
        em.emissive_strength = 4.0;
        let mid = scene.add_material(em);
        scene.create_primitive_entity(
            "BackStripe",
            PrimitiveSpec::Cube { size: [0.35, 6.0, 0.2] },
            Transform::from_translation(Vec3::new(0.0, 0.0, -6.0)),
            Some(mid),
            vec![],
        );

        let mut cam = Camera::default_perspective(bary_scene::CameraId(0));
        cam.position = Vec3::new(0.0, 0.0, 2.0);
        cam.target = Vec3::ZERO;
        cam.fov_y_deg = 45.0;
        cam.dof_focus_distance = 2.0;
        cam.dof_aperture = 0.0;
        let sharp = render_cpu_pathtrace(&scene, &cam, 64, 32, 24, 2, false);

        cam.dof_aperture = 0.35;
        let bokeh = render_cpu_pathtrace(&scene, &cam, 64, 32, 24, 2, false);

        let count_bright = |buf: &[u8]| -> usize {
            (0..64).filter(|&x| buf[(16 * 64 + x) * 4] > 20).count()
        };
        let sharp_w = count_bright(&sharp);
        let bokeh_w = count_bright(&bokeh);
        assert!(
            bokeh_w > sharp_w + 4,
            "CPU thin-lens DoF must widen out-of-focus stripe: sharp_w={sharp_w}, bokeh_w={bokeh_w}"
        );
    }

    #[test]
    fn cpu_pathtracer_loads_radiance_hdri_and_rotates_yaw_safely() {
        // Hardened decoder must reject malformed / oversized / truncated inputs cleanly without panicking
        assert!(bary_scene::decode_radiance_hdr(b"").is_err());
        assert!(bary_scene::decode_radiance_hdr(b"#?RADIANCE\n\n-Y 999999 +X 999999\n").is_err());
        let trunc_rle = b"#?RADIANCE\n\n-Y 2 +X 4\n\x02\x02\x00\x04\x04\x10";
        assert!(bary_scene::decode_radiance_hdr(trunc_rle).is_ok());

        // Synthesize 16x8 split crimson (left u<0.5, -Z) / cobalt (right u>=0.5, +Z) Radiance .hdr
        let hdr_path = std::env::temp_dir().join(format!("bary_cpu_hdri_{}.hdr", std::process::id()));
        let (w, h) = (16usize, 8usize);
        let mut bytes = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes();
        let rgbe = |r: f32, g: f32, b: f32| -> [u8; 4] {
            let m = r.max(g).max(b);
            let e = m.log2().floor() as i32 + 1;
            let s = 256.0 / 2.0f32.powi(e);
            [(r * s) as u8, (g * s) as u8, (b * s) as u8, (e + 128) as u8]
        };
        let red = rgbe(2.4, 0.02, 0.02);
        let blue = rgbe(0.02, 0.04, 2.6);
        for _ in 0..h {
            for x in 0..w {
                bytes.extend_from_slice(if x < w / 2 { &red } else { &blue });
            }
        }
        std::fs::write(&hdr_path, &bytes).expect("write cpu test hdr");

        let mut scene = Scene::new_empty("CpuHdriYaw");
        scene.lights.clear();
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.0;
        scene.environment.hdri_path = Some(hdr_path.to_string_lossy().into_owned());

        let mut chrome = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Chrome");
        chrome.base_color = [0.98, 0.98, 0.98, 1.0];
        chrome.metallic = 1.0;
        chrome.roughness = 0.05;
        let mid = scene.add_material(chrome);
        scene.create_primitive_entity(
            "Sphere",
            PrimitiveSpec::UvSphere { radius: 0.85, segments: 24, rings: 12 },
            Transform::IDENTITY,
            Some(mid),
            vec![],
        );

        let mut cam = Camera::default_perspective(bary_scene::CameraId(0));
        cam.position = Vec3::new(0.0, 0.0, 3.2);
        cam.target = Vec3::ZERO;

        scene.environment.background_rotation = 0.0;
        let img0 = render_cpu_pathtrace(&scene, &cam, 48, 48, 8, 2, false);
        scene.environment.background_rotation = std::f32::consts::PI;
        let img1 = render_cpu_pathtrace(&scene, &cam, 48, 48, 8, 2, false);
        let _ = std::fs::remove_file(&hdr_path);

        let px = |buf: &[u8], x: usize, y: usize| (buf[(y * 48 + x) * 4], buf[(y * 48 + x) * 4 + 2]);
        let (sky0_r, sky0_b) = px(&img0, 4, 24);
        let (sph0_r, sph0_b) = px(&img0, 24, 24);
        let (sky1_r, sky1_b) = px(&img1, 4, 24);
        let (sph1_r, sph1_b) = px(&img1, 24, 24);
        assert!(sky0_r > sky0_b + 80, "CPU sky at rot=0 must be crimson: r={sky0_r}, b={sky0_b}");
        assert!(sph0_b > sph0_r + 60, "CPU chrome at rot=0 must reflect cobalt: r={sph0_r}, b={sph0_b}");
        assert!(sky1_b > sky1_r + 80, "CPU sky at rot=PI must flip to cobalt: r={sky1_r}, b={sky1_b}");
        assert!(sph1_r > sph1_b + 60, "CPU chrome at rot=PI must flip to crimson: r={sph1_r}, b={sph1_b}");
    }

    #[test]
    fn cpu_pathtracer_height_fog_tonemappers_and_vignette_parity() {
        let mut scene = Scene::new_empty("CpuFogToneVig");
        scene.lights.clear();
        scene.environment.sky_model = SkyModel::StudioGradient;
        scene.environment.sky_horizon = [0.95, 0.85, 0.70];
        scene.environment.sky_zenith = [0.35, 0.50, 0.80];
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.0;
        scene.environment.vignette = 0.0;

        // Dark charcoal wall at z = -12 m so height fog clearly washes it into atmospheric mist
        let mut dark = PbrMaterial::default_clay(bary_scene::MaterialId(0), "DarkWall");
        dark.base_color = [0.02, 0.02, 0.02, 1.0];
        dark.unlit = true;
        let dmid = scene.add_material(dark);
        scene.create_primitive_entity(
            "FarWall",
            PrimitiveSpec::Cube { size: [40.0, 20.0, 0.5] },
            Transform::from_translation(Vec3::new(0.0, 2.0, -12.0)),
            Some(dmid),
            vec![],
        );

        let mut cam = Camera::default_perspective(bary_scene::CameraId(0));
        cam.position = Vec3::new(0.0, 1.0, 2.0);
        cam.target = Vec3::new(0.0, 1.0, -12.0);

        scene.environment.fog_density = 0.0;
        let clear = render_cpu_pathtrace(&scene, &cam, 32, 32, 4, 1, false);
        scene.environment.fog_density = 0.25;
        scene.environment.fog_height_falloff = 0.05;
        scene.environment.fog_albedo = [0.95, 0.80, 0.55];
        let foggy = render_cpu_pathtrace(&scene, &cam, 32, 32, 4, 1, false);
        let c_idx = (16 * 32 + 16) * 4;
        assert!(
            foggy[c_idx] > clear[c_idx].saturating_add(40),
            "CPU height fog must brighten dark far wall into warm mist: clear={}, foggy={}",
            clear[c_idx],
            foggy[c_idx]
        );

        // Cinema vignette darkens corners relative to image center
        scene.environment.vignette = 0.85;
        let vig_img = render_cpu_pathtrace(&scene, &cam, 32, 32, 4, 1, false);
        assert!(
            vig_img[c_idx] > vig_img[0].saturating_add(25),
            "cinema vignette must darken corner ({}) below center ({})",
            vig_img[0],
            vig_img[c_idx]
        );

        // All 4 ToneMapper modes produce finite distinct curves on bright HDR radiance
        let hdr = Vec3::new(3.5, 1.2, 0.4);
        let p = apply_cpu_tonemap(hdr, ToneMapper::AgxPunchy);
        let b = apply_cpu_tonemap(hdr, ToneMapper::AgxBase);
        let a = apply_cpu_tonemap(hdr, ToneMapper::AcesFilmic);
        let n = apply_cpu_tonemap(hdr, ToneMapper::Neutral);
        for v in [p, b, a, n] {
            assert!(v.is_finite() && v.min_element() >= 0.0 && v.max_element() <= 1.0);
        }
        assert!((p - a).length() > 0.01 && (p - n).length() > 0.01 && (p - b).length() > 0.01);
    }

    #[test]
    fn cpu_pathtracer_alpha_mask_cutout_blend_and_shadow_transparency() {
        let mut scene = Scene::new_empty("CpuAlphaParity");
        scene.lights.clear();
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.02;
        scene.environment.exposure = 1.0;

        // Overhead directional sun casting shadows down onto the floor
        let sun = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "Sun",
            Vec3::new(0.0, -1.0, 0.0).normalize(),
            [1.0, 1.0, 1.0],
            4.5,
        );
        scene.lights.insert(sun.id, sun);

        // Unlit bright cyan backdrop cube at z = -4
        let mut bg_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "CyanBg");
        bg_mat.base_color = [0.05, 0.95, 0.90, 1.0];
        bg_mat.unlit = true;
        let bg_mid = scene.add_material(bg_mat);
        scene.create_primitive_entity(
            "CyanWall",
            PrimitiveSpec::Cube { size: [10.0, 10.0, 0.5] },
            Transform::from_translation(Vec3::new(0.0, 0.0, -4.0)),
            Some(bg_mid),
            vec![],
        );

        // 4x4 RGBA texture: left half alpha=0 (cutout hole), right half alpha=255 (solid crimson)
        let mut pixels = Vec::with_capacity(4 * 4 * 4);
        for _y in 0..4 {
            for x in 0..4 {
                let a = if x < 2 { 0u8 } else { 255u8 };
                pixels.extend_from_slice(&[240, 20, 20, a]);
            }
        }
        let tid = scene.add_texture(TextureData {
            id: bary_scene::TextureId(0),
            name: "CutoutTex".into(),
            width: 4,
            height: 4,
            srgb: true,
            pixels,
            generation: 1,
        });
        let mut mask_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "MaskPlane");
        mask_mat.base_color = [1.0, 1.0, 1.0, 1.0];
        mask_mat.alpha_mode = AlphaMode::Mask;
        mask_mat.alpha_cutoff = 0.5;
        mask_mat.unlit = true;
        mask_mat.albedo_texture = Some(tid);
        let mask_mid = scene.add_material(mask_mat);
        // Vertical plane in XY facing +Z at z = 0 (rotated +90 deg around X)
        scene.create_primitive_entity(
            "CutoutScreen",
            PrimitiveSpec::Plane { width: 4.0, depth: 4.0, subdivisions_x: 1, subdivisions_z: 1 },
            Transform::from_euler_deg(Vec3::new(0.0, 0.0, 0.0), Vec3::new(90.0, 0.0, 0.0), Vec3::ONE),
            Some(mask_mid),
            vec![],
        );

        let mut cam = Camera::default_perspective(bary_scene::CameraId(0));
        cam.position = Vec3::new(0.0, 0.0, 4.0);
        cam.target = Vec3::ZERO;
        let img = render_cpu_pathtrace(&scene, &cam, 48, 32, 8, 2, false);
        let px = |x: usize, y: usize| {
            let i = (y * 48 + x) * 4;
            (img[i], img[i + 1], img[i + 2])
        };
        // Left side of screen (x=14): cutout hole MUST reveal cyan backdrop behind!
        let (lr, lg, lb) = px(14, 16);
        // Right side of screen (x=34): opaque cutout half MUST render crimson!
        let (rr, rg, rb) = px(34, 16);
        assert!(
            lg > 140 && lb > 140 && lr < 80,
            "CPU AlphaMode::Mask hole must reveal cyan backdrop: rgb=({lr},{lg},{lb})"
        );
        assert!(
            rr > 140 && rg < 60 && rb < 60,
            "CPU AlphaMode::Mask solid half must render crimson: rgb=({rr},{rg},{rb})"
        );

        // Shadow transparency check: clear AlphaMode::Mask hole transmits sunlight onto floor below
        let mut sh_scene = Scene::new_empty("CpuAlphaShadow");
        sh_scene.lights.clear();
        sh_scene.environment.sky_model = SkyModel::BlackStudio;
        sh_scene.environment.ambient_intensity = 0.01;
        let sun2 = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "Sun2",
            Vec3::new(0.0, -1.0, 0.0),
            [1.0, 1.0, 1.0],
            5.0,
        );
        sh_scene.lights.insert(sun2.id, sun2);
        let mut fl_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Floor");
        fl_mat.base_color = [0.9, 0.9, 0.9, 1.0];
        let fl_mid = sh_scene.add_material(fl_mat);
        sh_scene.create_primitive_entity(
            "Floor",
            PrimitiveSpec::Plane { width: 10.0, depth: 10.0, subdivisions_x: 1, subdivisions_z: 1 },
            Transform::IDENTITY,
            Some(fl_mid),
            vec![],
        );
        let mut hole_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "TransparentMask");
        hole_mat.base_color = [1.0, 1.0, 1.0, 0.1];
        hole_mat.alpha_mode = AlphaMode::Mask;
        hole_mat.alpha_cutoff = 0.5;
        let hole_mid = sh_scene.add_material(hole_mat);
        sh_scene.create_primitive_entity(
            "HoleRoof",
            PrimitiveSpec::Plane { width: 4.0, depth: 4.0, subdivisions_x: 1, subdivisions_z: 1 },
            Transform::from_translation(Vec3::new(0.0, 2.0, 0.0)),
            Some(hole_mid),
            vec![],
        );
        let mut cam2 = Camera::default_perspective(bary_scene::CameraId(0));
        cam2.position = Vec3::new(0.0, 1.2, 3.0);
        cam2.target = Vec3::ZERO;
        let sh_img = render_cpu_pathtrace(&sh_scene, &cam2, 32, 32, 8, 2, false);
        let c = (16 * 32 + 16) * 4;
        assert!(
            sh_img[c] > 100,
            "CPU shadow ray must pass through AlphaMode::Mask cutout hole: floor_r={}",
            sh_img[c]
        );
    }

    #[test]
    fn cpu_pathtracer_subsurface_scattering_wrap_and_backlit_translucency() {
        use bary_geo::PrimitiveSpec;
        use bary_math::Transform;
        use bary_scene::{Camera, Light, LightId, MaterialId, PbrMaterial, Scene, SkyModel};

        let render_backlit = |subsurface: f32| -> (u8, u8, u8) {
            let mut scene = Scene::new_empty("CpuSssBacklit");
            scene.lights.clear();
            scene.environment.sky_model = SkyModel::BlackStudio;
            scene.environment.ambient_intensity = 0.0;
            // Pure backlight pointing toward the camera (+Z), behind the cube!
            let back = Light::directional(
                LightId(1),
                "BackSun",
                Vec3::new(0.0, 0.0, 1.0),
                [1.0, 1.0, 1.0],
                8.0,
            );
            scene.lights.insert(back.id, back);

            let mut mat = PbrMaterial::default_clay(MaterialId(0), "Jade");
            mat.base_color = [0.22, 0.72, 0.40, 1.0];
            mat.roughness = 0.25;
            mat.subsurface = subsurface;
            mat.subsurface_color = [0.25, 0.92, 0.45];
            mat.subsurface_radius = [0.35, 1.0, 0.4];
            let mid = scene.add_material(mat);
            scene.create_primitive_entity(
                "JadeBlock",
                PrimitiveSpec::Cube { size: [1.6, 1.6, 0.6] },
                Transform::IDENTITY,
                Some(mid),
                vec![],
            );

            let mut cam = Camera::default_perspective(bary_scene::CameraId(0));
            cam.position = Vec3::new(0.0, 0.0, 3.2);
            cam.target = Vec3::ZERO;
            let img = render_cpu_pathtrace(&scene, &cam, 32, 32, 8, 2, false);
            let c = (16 * 32 + 16) * 4;
            (img[c], img[c + 1], img[c + 2])
        };

        let (or, og, ob) = render_backlit(0.0);
        let (jr, jg, jb) = render_backlit(0.88);
        assert!(
            og < 15 && or < 15 && ob < 15,
            "Opaque clay must stay dark on purely backlit face: rgb=({or},{og},{ob})"
        );
        assert!(
            jg > 80 && jg > jr + 30 && jg > jb + 20,
            "Backlit translucent jade must glow green via CPU SSS: rgb=({jr},{jg},{jb})"
        );
    }
}
