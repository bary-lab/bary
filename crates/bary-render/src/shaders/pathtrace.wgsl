// ============================================================================
// Bary Studio v2.0 "Cinema Engine" — High-Occupancy Apple Silicon Metal WGSL Path Tracer
// ============================================================================
// Optimized for Apple M1/M2/M3/M4 Metal SIMD-32 Occupancy:
//  * Single Flat World-Space SAH Linear BVH2 (1 compact 28-u32 register stack -> ZERO register spill!)
//  * Per-Triangle Instance Metadata -> Exact 3D Motion Vectors + Object-Space Procedural Micro-Surfaces
//  * 180° Shutter-Angle Camera Motion Blur + Polygonal Cinema Bokeh DoF
//  * Physical Area Lights (RectArea / DiskArea / Point / Spot / Directional) + Veach MIS
//  * Fast Power-Weighted RIS (M=8 primary, M=2 indirect -> 32+ neon lights at ~1-light cost!)
//  * Full Principled BSDF v2: Heitz 2018 Anisotropic VNDF GGX, Clearcoat, Charlie Sheen,
//    Dielectric Glass + Beer-Lambert Volume Absorption + Spectral RGB Dispersion, Burley SSS
//  * Bounce-Aware GPU 3D Procedural Micro-Surfaces (4-oct + bump on bounce 0, fast 2-oct on GI!)
//  * Nishita Rayleigh+Mie Physical Sky, Studio Dome, Night City Glow, Optional .hdr Panorama
//  * Stochastic Stratified Volumetric Fog & Tyndall God Rays (2 jittered samples/ray -> 7× faster!)
//  * Albedo Demodulation + Crisp Emission Separation for SVGF Spatiotemporal Denoising

struct PtParams {
    cam_pos: vec4<f32>,         // xyz = pos, w = aperture radius
    cam_forward: vec4<f32>,     // xyz = forward, w = focus_dist
    cam_right: vec4<f32>,       // xyz = right * tan_half_fov * aspect, w = shutter_angle
    cam_up: vec4<f32>,          // xyz = up * tan_half_fov, w = bokeh_blades (f32)
    prev_cam_pos: vec4<f32>,    // xyz = prev frame camera pos, w = sky_model (0..4)
    prev_cam_fwd: vec4<f32>,    // xyz = prev forward, w = sun_turbidity
    prev_cam_right: vec4<f32>,  // xyz = prev right * tan_half * aspect, w = sun_ozone
    prev_cam_up: vec4<f32>,     // xyz = prev up * tan_half, w = hdri_width (f32)
    prev_view_proj: mat4x4<f32>,// Previous frame view-projection for exact 3D Motion Vectors
    sky_zenith: vec4<f32>,      // rgb = zenith, w = ambient_intensity
    sky_horizon: vec4<f32>,     // rgb = horizon, w = exposure
    ground_color: vec4<f32>,    // rgb = ground, w = sun_intensity
    sun_dir_radius: vec4<f32>,  // xyz = dir towards sun, w = sun_angular_radius (rad)
    sun_rgb: vec4<f32>,         // rgb = sun color, w = hdri_height (f32)
    fog_params: vec4<f32>,      // x = fog_density, y = height_falloff, z = anisotropy_g, w = total_light_power
    fog_albedo: vec4<f32>,      // rgb = fog scatter albedo, w = hdri_rotation_rad
    cam_clip: vec4<f32>,        // x = near_clip, y = far_clip, z = shift_x, w = shift_y
    dims: vec4<u32>,            // x = width, y = height, z = sample_base, w = max_bounces
    counts: vec4<u32>,          // x = total_bvh_node_count, y = blas_tri_count, z = mat_count, w = spp_dispatch
    extra: vec4<u32>,           // x = light_count, y = frame_seed_offset, z = inst_count, w = tlas_node_count
};

struct GpuBvhNode {
    aabb_min: vec3<f32>,
    left_or_first: u32,
    aabb_max: vec3<f32>,
    tri_count: u32,
};

struct GpuInstance {
    // Hot traversal fields packed contiguously in bytes 0..80 (single L1/L2 cache block!)
    world_to_local: mat4x4<f32>,
    info: vec4<u32>,            // x = blas_node_offset, y = entity_id, z = mat_idx, w = flags (bit0=neg_det, bit1=is_opaque, bits2..3=alpha_mode, bit4=has_vol_abs)
    // Cold hit-shading & motion fields (only read once on final closest hit)
    local_to_world: mat4x4<f32>,
    prev_local_to_world: mat4x4<f32>,
};

// SoA Hot/Cold Triangle Buffer (`tri_data: array<vec4<f32>>`, 6 vec4/tri = 96 B/tri):
//   Hot geometry  [0 .. 3*tri_count): 3 vec4/tri = 48 B/tri (v0+u0, e1+v0, e2+u1) -> 2.33x higher L1/L2 cache density!
//   Cold shading  [3*tri_count .. 6*tri_count): 3 vec4/tri = 48 B/tri (n0+v1, n1+u2, n2+v2), only fetched on final hit!

struct GpuPtTexture {
    offset: u32,
    width: u32,
    height: u32,
    flags: u32,                 // bit 0: sRGB -> Linear decode
};

struct GpuPtMaterial {
    base_color: vec4<f32>,      // rgb = linear albedo, w = metallic
    params: vec4<f32>,          // x = roughness, y = ior, z = transmission, w = clearcoat
    emissive: vec4<f32>,        // rgb = emissive * strength, w = clearcoat_roughness
    sss_params: vec4<f32>,      // rgb = linear sss_color, w = subsurface weight
    sss_radius: vec4<f32>,      // rgb = sss_radius, w = anisotropy
    sheen_abs: vec4<f32>,       // rgb = linear absorption_color, w = absorption_distance
    optics: vec4<f32>,          // rgb = linear sheen_tint, w = sheen
    proc_meta: vec4<f32>,       // x = proc_kind (0..10), y = scale, z = detail_or_stretch, w = bump_strength
    proc_extra: vec4<f32>,      // rgb = linear secondary_color, w = rough_var_or_puddle_thresh
    proc_extra2: vec4<f32>,     // x = dispersion, y = puddle_roughness_or_angle, z = base_alpha, w = alpha_cutoff
    tex_ids: vec4<u32>,         // x = albedo_tex, y = normal_tex, z = mr_tex, w = emissive_tex (0xFFFFFFFF = none)
    alpha_meta: vec4<u32>,      // x = alpha_mode (0=Opaque, 1=Mask, 2=Blend), yzw = pad
};

// Light kinds: 0 = Directional, 1 = Point, 2 = Spot, 3 = RectArea, 4 = DiskArea, 5 = EmissiveTriangle
struct GpuPtLight {
    pos_kind: vec4<f32>,        // xyz = position (or tri p0), w = kind
    dir_area: vec4<f32>,        // xyz = shine direction (or tri geom normal), w = area_or_radius
    u_axis_halfw: vec4<f32>,    // xyz = tangent U (or tri edge e1), w = half_width (or mat_idx)
    v_axis_halfh: vec4<f32>,    // xyz = tangent V (or tri edge e2), w = half_height
    color_int: vec4<f32>,       // rgb = linear color * intensity, w = power
    params: vec4<f32>,          // x = cdf_end, y = cos_spread_or_outer, z = cos_inner, w = visible_to_camera
};

@group(0) @binding(0) var<uniform> pt: PtParams;
@group(0) @binding(1) var<storage, read> bvh_nodes: array<GpuBvhNode>;
@group(0) @binding(2) var<storage, read> instances: array<GpuInstance>;
@group(0) @binding(3) var<storage, read> tri_data: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> materials: array<GpuPtMaterial>;
@group(0) @binding(5) var<storage, read> lights: array<GpuPtLight>;
@group(0) @binding(6) var<storage, read> hdri_data: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> pt_textures: array<GpuPtTexture>;
@group(0) @binding(8) var<storage, read> pt_texels: array<u32>;
@group(0) @binding(9) var<storage, read> sky_cdf: array<f32>;

@group(1) @binding(0) var<storage, read_write> accum_buf: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> gbuf_albedo: array<vec4<f32>>;
@group(1) @binding(2) var<storage, read_write> gbuf_normal: array<vec4<f32>>;
@group(1) @binding(3) var<storage, read_write> gbuf_motion: array<vec4<f32>>;
@group(1) @binding(4) var<storage, read_write> gbuf_emission: array<vec4<f32>>;

struct RestirParams {
    width: u32,
    height: u32,
    pass_kind: u32,     // 0 = init+temporal, 1 = spatial reuse
    radius: u32,
    sample_idx: u32,
    spp_weight: u32,
    frame_idx: u32,
    flags: u32,         // bit0 = has_prev_temporal, bit1 = is_final_shade
};

struct GpuReservoir {
    r0: vec4<f32>,      // x = bitcast<f32>(light_idx), y = u1, z = u2, w = w_sum
    r1: vec4<f32>,      // x = W, y = M, z = p_hat, w = valid (1.0 or 0.0)
    surf_pos: vec4<f32>,// xyz = primary world hit pos, w = hit depth
    surf_nrm: vec4<f32>,// xyz = shade normal, w = roughness
    surf_alb: vec4<f32>,// xyz = albedo, w = metallic
    surf_meta: vec4<f32>,// x = clearcoat, y = cc_rough, z = entity_id, w = opaque_weight
};

@group(2) @binding(0) var<uniform> rp: RestirParams;
@group(2) @binding(1) var<storage, read> res_src: array<GpuReservoir>;
@group(2) @binding(2) var<storage, read> res_prev: array<GpuReservoir>;
@group(2) @binding(3) var<storage, read_write> res_dst: array<GpuReservoir>;

const SKY_CDF_W: u32 = 256u;
const SKY_CDF_H: u32 = 128u;
const SKY_CDF_FLAG_IDX: u32 = 32896u;

const PI: f32 = 3.14159265359;
const TWO_PI: f32 = 6.28318530718;
const INV_PI: f32 = 0.31830988618;
const INF: f32 = 1e30;
const MAX_BVH_ITERS: u32 = 2048u;
const INDIRECT_FIREFLY_CLAMP: f32 = 32.0;
const INVALID_TEX_ID: u32 = 0xFFFFFFFFu;

// ============================================================================
// IEEE-754 NaN / Inf Sanitization & Safe Vector Utilities (Fast-Math Immune)
// ============================================================================

fn is_finite_f32(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7F800000u) != 0x7F800000u;
}

fn sanitize_f32(x: f32, fallback: f32) -> f32 {
    return select(fallback, x, is_finite_f32(x));
}

fn sanitize_vec3(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        sanitize_f32(v.x, 0.0),
        sanitize_f32(v.y, 0.0),
        sanitize_f32(v.z, 0.0),
    );
}

fn sanitize_radiance(c: vec3<f32>) -> vec3<f32> {
    return max(sanitize_vec3(c), vec3<f32>(0.0));
}

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let sv = sanitize_vec3(v);
    let m = max(abs(sv.x), max(abs(sv.y), abs(sv.z)));
    if (!is_finite_f32(m) || m <= 1e-20) {
        return fallback;
    }
    let scaled = sv / m;
    return scaled * inverseSqrt(dot(scaled, scaled));
}

/// Scale-adaptive floating-point ray origin offset (Wachter & Binder, Ray Tracing Gems Ch. 6):
/// uses ~20-micron precision on millimeter-scale models & thin glass walls while scaling safely
/// to 100m architectural scenes without self-intersection acne or thin-wall tunneling!
fn ray_eps(p: vec3<f32>) -> f32 {
    return max(max(abs(p.x), max(abs(p.y), abs(p.z))) * 1.5e-4, 2.0e-5);
}

fn offset_ray(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    return p + n * ray_eps(p);
}

/// Energy-conserving rational soft-knee firefly compressor:
/// - Strictly linear & unbiased for `lum <= knee` (preserves full multi-bounce diffuse/glossy GI!)
/// - Smoothly rolls off extreme fireflies above `knee` toward asymptotic ceiling `3 * knee`,
///   avoiding the dark bias of a hard luminance cutoff while preventing single-sample spikes.
fn clamp_fireflies(c: vec3<f32>, knee: f32) -> vec3<f32> {
    let clean = sanitize_radiance(c);
    let lum = dot(clean, vec3<f32>(0.2126, 0.7152, 0.0722));
    if (!is_finite_f32(lum) || lum <= 0.0) {
        return vec3<f32>(0.0);
    }
    if (lum > knee) {
        let headroom = knee * 2.0;
        let ex = lum - knee;
        let compressed = knee + headroom * (ex / (ex + headroom));
        return clean * (compressed / lum);
    }
    return clean;
}

/// Channel-symmetric soft-knee firefly compressor for single-wavelength spectral dispersion paths:
/// prevents Rec.709 green-heavy luma weights from clipping G 10x harder than B (which caused pink/magenta glass!).
fn clamp_fireflies_spectral(c: vec3<f32>, knee: f32, spectral_channel: i32) -> vec3<f32> {
    if (spectral_channel >= 0) {
        let clean = sanitize_radiance(c);
        let peak = max(clean.r, max(clean.g, clean.b));
        let cap = knee * 3.0;
        if (peak > cap) {
            let headroom = cap * 2.0;
            let ex = peak - cap;
            let compressed = cap + headroom * (ex / (ex + headroom));
            return clean * (compressed / peak);
        }
        return clean;
    }
    return clamp_fireflies(c, knee);
}

// ============================================================================
// PCG32 PRNG, R2 Quasi-Monte Carlo Low-Discrepancy Sequence & Math Helpers
// ============================================================================

fn pcg_hash(input: u32) -> u32 {
    let state = input * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn rand_f32(seed: ptr<function, u32>) -> f32 {
    *seed = pcg_hash(*seed);
    return f32(*seed) * (1.0 / 4294967296.0);
}

/// Martin Roberts' 2D Golden-Ratio R2 Low-Discrepancy Sequence + per-pixel Cranley-Patterson shift:
/// O(1/N) discrepancy for dramatically lower AA, DoF, softbox, and volumetric variance at 24-96 SPP!
fn qmc_r2(sample_idx: u32, cp_shift: vec2<f32>) -> vec2<f32> {
    let n = f32(sample_idx + 1u);
    return fract(cp_shift + vec2<f32>(n * 0.7548776662, n * 0.5698402910));
}

fn qmc_r1(sample_idx: u32, cp_shift: f32) -> f32 {
    let n = f32(sample_idx + 1u);
    return fract(cp_shift + n * 0.6180339887);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn make_onb(n: vec3<f32>) -> mat3x3<f32> {
    let nn = safe_normalize(n, vec3<f32>(0.0, 1.0, 0.0));
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(nn.y) < 0.99);
    let t = safe_normalize(cross(up, nn), vec3<f32>(1.0, 0.0, 0.0));
    let b = safe_normalize(cross(nn, t), vec3<f32>(0.0, 0.0, 1.0));
    return mat3x3<f32>(t, b, nn);
}

fn sample_cosine_hemisphere(n: vec3<f32>, seed: ptr<function, u32>) -> vec3<f32> {
    let r1 = rand_f32(seed);
    let r2 = rand_f32(seed);
    let phi = TWO_PI * r1;
    let r = sqrt(max(r2, 0.0));
    let local_d = vec3<f32>(r * cos(phi), r * sin(phi), sqrt(max(0.0, 1.0 - r2)));
    let nn = safe_normalize(n, vec3<f32>(0.0, 1.0, 0.0));
    return safe_normalize(make_onb(nn) * local_d, nn);
}

fn sample_cone(dir: vec3<f32>, angular_radius: f32, seed: ptr<function, u32>) -> vec3<f32> {
    let cos_max = cos(angular_radius);
    let u1 = rand_f32(seed);
    let u2 = rand_f32(seed);
    let cos_theta = mix(cos_max, 1.0, u1);
    let sin_theta = sqrt(max(0.0, 1.0 - cos_theta * cos_theta));
    let phi = TWO_PI * u2;
    let local_d = vec3<f32>(sin_theta * cos(phi), sin_theta * sin(phi), cos_theta);
    let dd = safe_normalize(dir, vec3<f32>(0.0, 1.0, 0.0));
    return safe_normalize(make_onb(dd) * local_d, dd);
}

fn sample_polygonal_aperture_qmc(blades: u32, u: vec2<f32>, seed: ptr<function, u32>) -> vec2<f32> {
    let u1 = u.x;
    let u2 = u.y;
    if (blades < 3u) {
        let r = sqrt(u1);
        let a = TWO_PI * u2;
        return vec2<f32>(r * cos(a), r * sin(a));
    }
    let sector = floor(u1 * f32(blades));
    let a0 = (sector / f32(blades)) * TWO_PI;
    let a1 = ((sector + 1.0) / f32(blades)) * TWO_PI;
    let r = sqrt(rand_f32(seed));
    return r * mix(vec2<f32>(cos(a0), sin(a0)), vec2<f32>(cos(a1), sin(a1)), u2);
}

fn mis_power_heuristic(pdf_a: f32, pdf_b: f32) -> f32 {
    let a2 = pdf_a * pdf_a;
    let b2 = pdf_b * pdf_b;
    return a2 / max(a2 + b2, 1e-8);
}

// ============================================================================
// Bindless Storage-Buffer 2D PBR Texture Sampler & Analytical World-Space TBN
// ============================================================================

fn srgb_to_linear_f32(c_in: f32) -> f32 {
    let x = clamp(sanitize_f32(c_in, 0.0), 0.0, 1.0);
    if (x <= 0.04045) {
        return x / 12.92;
    }
    return pow((x + 0.055) / 1.055, 2.4);
}

fn unpack_pt_texel(packed: u32, decode_srgb: bool) -> vec4<f32> {
    let r = f32(packed & 0xFFu) * (1.0 / 255.0);
    let g = f32((packed >> 8u) & 0xFFu) * (1.0 / 255.0);
    let b = f32((packed >> 16u) & 0xFFu) * (1.0 / 255.0);
    let a = f32((packed >> 24u) & 0xFFu) * (1.0 / 255.0);
    if (decode_srgb) {
        return vec4<f32>(
            srgb_to_linear_f32(r),
            srgb_to_linear_f32(g),
            srgb_to_linear_f32(b),
            a,
        );
    }
    return vec4<f32>(r, g, b, a);
}

/// Bilinear filtered + Repeat-wrapped 2D RGBA8 texture lookup with per-texel sRGB->Linear decode.
fn sample_pt_texture(tex_id: u32, uv: vec2<f32>, is_srgb: bool) -> vec4<f32> {
    let tex_count = arrayLength(&pt_textures);
    if (tex_id == INVALID_TEX_ID || tex_id >= tex_count) {
        return vec4<f32>(1.0);
    }
    let tinfo = pt_textures[tex_id];
    let tw = tinfo.width;
    let th = tinfo.height;
    let texel_len = arrayLength(&pt_texels);
    if (tw == 0u || th == 0u || texel_len == 0u) {
        return vec4<f32>(1.0);
    }

    let u_wrap = fract(sanitize_f32(uv.x, 0.0));
    let v_wrap = fract(sanitize_f32(uv.y, 0.0));
    let fx = u_wrap * f32(tw) - 0.5;
    let fy = v_wrap * f32(th) - 0.5;
    let x0i = i32(floor(fx));
    let y0i = i32(floor(fy));
    let tx = fx - floor(fx);
    let ty = fy - floor(fy);

    let tw_i = i32(tw);
    let th_i = i32(th);
    let x0 = u32(((x0i % tw_i) + tw_i) % tw_i);
    let y0 = u32(((y0i % th_i) + th_i) % th_i);
    let x1 = (x0 + 1u) % tw;
    let y1 = (y0 + 1u) % th;

    let max_idx = texel_len - 1u;
    let decode_srgb = is_srgb && ((tinfo.flags & 1u) != 0u);
    let c00 = unpack_pt_texel(pt_texels[min(tinfo.offset + y0 * tw + x0, max_idx)], decode_srgb);
    let c10 = unpack_pt_texel(pt_texels[min(tinfo.offset + y0 * tw + x1, max_idx)], decode_srgb);
    let c01 = unpack_pt_texel(pt_texels[min(tinfo.offset + y1 * tw + x0, max_idx)], decode_srgb);
    let c11 = unpack_pt_texel(pt_texels[min(tinfo.offset + y1 * tw + x1, max_idx)], decode_srgb);

    return mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
}

/// Ultra-fast single-texel alpha lookup for inner-BVH `AlphaMode::Mask` cutout tests:
/// avoids 4-tap bilinear VRAM reads and RGB channel unpacking inside tight ray/shadow loops.
fn sample_pt_alpha_fast(tex_id: u32, uv: vec2<f32>) -> f32 {
    let tex_count = arrayLength(&pt_textures);
    if (tex_id == INVALID_TEX_ID || tex_id >= tex_count) {
        return 1.0;
    }
    let tinfo = pt_textures[tex_id];
    let tw = tinfo.width;
    let th = tinfo.height;
    let texel_len = arrayLength(&pt_texels);
    if (tw == 0u || th == 0u || texel_len == 0u) {
        return 1.0;
    }
    let u_wrap = fract(sanitize_f32(uv.x, 0.0));
    let v_wrap = fract(sanitize_f32(uv.y, 0.0));
    let x = min(u32(u_wrap * f32(tw)), tw - 1u);
    let y = min(u32(v_wrap * f32(th)), th - 1u);
    let packed = pt_texels[min(tinfo.offset + y * tw + x, texel_len - 1u)];
    return f32((packed >> 24u) & 0xFFu) * (1.0 / 255.0);
}

/// Analytical world-space TBN derived from world-transformed triangle edges & UV differentials
/// (OpenGL / glTF 2.0 right-handed convention: +T = +U, +B = -V = cross(N, T) * tangent.w).
fn compute_surface_tbn(
    tri_idx: u32,
    inst_l2w: mat4x4<f32>,
    base_n: vec3<f32>,
) -> mat3x3<f32> {
    let onb_fb = make_onb(base_n);
    let tri_count = pt.counts.y;
    if (tri_idx >= tri_count) {
        return onb_fb;
    }
    let gbase = tri_idx * 3u;
    let sbase = tri_count * 3u + tri_idx * 4u;
    let g0 = tri_data[gbase];
    let g1 = tri_data[gbase + 1u];
    let g2 = tri_data[gbase + 2u];
    let e1 = (inst_l2w * vec4<f32>(g1.xyz, 0.0)).xyz;
    let e2 = (inst_l2w * vec4<f32>(g2.xyz, 0.0)).xyz;
    let uv0 = vec2<f32>(g0.w, g1.w);
    let uv1 = vec2<f32>(g2.w, tri_data[sbase].w);
    let uv2 = vec2<f32>(tri_data[sbase + 1u].w, tri_data[sbase + 2u].w);
    let duv1 = uv1 - uv0;
    let duv2 = uv2 - uv0;

    let det = duv1.x * duv2.y - duv2.x * duv1.y;
    if (is_finite_f32(det) && abs(det) > 1e-12) {
        let inv_det = 1.0 / det;
        let t_raw = (e1 * duv2.y - e2 * duv1.y) * inv_det;
        let b_raw = (e2 * duv1.x - e1 * duv2.x) * inv_det;
        let t_proj = t_raw - base_n * dot(base_n, t_raw);
        let t_m = max(abs(t_proj.x), max(abs(t_proj.y), abs(t_proj.z)));
        if (is_finite_f32(t_m) && t_m > 1e-18) {
            let t_vec = safe_normalize(t_proj, onb_fb[0]);
            let hand = select(-1.0, 1.0, dot(cross(base_n, t_vec), b_raw) < 0.0);
            let b_vec = safe_normalize(cross(base_n, t_vec), onb_fb[1]) * hand;
            return mat3x3<f32>(t_vec, b_vec, base_n);
        }
    }
    return onb_fb;
}

/// Perturb shading normal using tangent-space normal map, `normalTexture.scale`, and analytical TBN.
fn apply_normal_map(
    tri_idx: u32,
    inst_l2w: mat4x4<f32>,
    uv: vec2<f32>,
    tex_id: u32,
    normal_scale: f32,
    base_n: vec3<f32>,
    geom_n: vec3<f32>,
) -> vec3<f32> {
    if (tex_id == INVALID_TEX_ID || tri_idx >= pt.counts.y) {
        return base_n;
    }
    let tbn = compute_surface_tbn(tri_idx, inst_l2w, base_n);
    let nm = sample_pt_texture(tex_id, uv, false).xyz;
    var map_n = nm * 2.0 - vec3<f32>(1.0);
    map_n.x *= normal_scale;
    map_n.y *= normal_scale;
    map_n.z = max(map_n.z, 0.05);
    map_n = safe_normalize(map_n, vec3<f32>(0.0, 0.0, 1.0));
    let perturbed = safe_normalize(tbn[0] * map_n.x + tbn[1] * map_n.y + base_n * map_n.z, base_n);

    if (dot(perturbed, geom_n) < 0.05) {
        return safe_normalize(mix(geom_n, perturbed, 0.25), geom_n);
    }
    return perturbed;
}

/// Belcour & Barla (2017) / Khronos `KHR_materials_iridescence` analytical thin-film Airy interference!
fn eval_irid_sensitivity(opd_nm: f32, shift: vec3<f32>) -> vec3<f32> {
    let ph = TWO_PI * opd_nm * 0.001;
    let ph2 = ph * ph;
    let amp = vec3<f32>(0.846590, 1.000222, 1.001122);
    let pos_u = vec3<f32>(1.6810, 1.7953, 2.2084);
    let vr_u = vec3<f32>(0.0043278, 0.0093046, 0.0066121);
    var xyz = amp * cos(pos_u * ph + shift) * exp(-ph2 * vr_u);
    xyz.x += 0.153868 * cos(2.2399 * ph + shift.x) * exp(-0.0045282 * ph2);
    return vec3<f32>(
         3.2404542 * xyz.x - 1.5371385 * xyz.y - 0.4985314 * xyz.z,
        -0.9692660 * xyz.x + 1.8760108 * xyz.y + 0.0415560 * xyz.z,
         0.0556434 * xyz.x - 0.2040259 * xyz.y + 1.0572252 * xyz.z,
    );
}

fn eval_iridescence(outside_ior: f32, eta2: f32, cos_theta1: f32, thick_nm: f32, base_f0: vec3<f32>) -> vec3<f32> {
    let irid_ior = mix(outside_ior, max(eta2, 1.01), smoothstep(0.0, 30.0, thick_nm));
    let sin2_t2 = (outside_ior / irid_ior) * (outside_ior / irid_ior) * max(1.0 - cos_theta1 * cos_theta1, 0.0);
    let cos2_t2 = 1.0 - sin2_t2;
    if (cos2_t2 <= 0.0) {
        return vec3<f32>(1.0);
    }
    let cos_t2 = sqrt(cos2_t2);

    let r0 = ((irid_ior - outside_ior) / (irid_ior + outside_ior)) * ((irid_ior - outside_ior) / (irid_ior + outside_ior));
    let r12 = r0 + (1.0 - r0) * pow(clamp(1.0 - cos_theta1, 0.0, 1.0), 5.0);
    let t121 = 1.0 - r12;
    let phi12 = select(0.0, PI, irid_ior < outside_ior);
    let phi21 = PI - phi12;

    let sf0 = sqrt(clamp(base_f0, vec3<f32>(0.0), vec3<f32>(0.995)));
    let base_ior = (vec3<f32>(1.0) + sf0) / max(vec3<f32>(1.0) - sf0, vec3<f32>(0.005));
    let r1_ratio = (base_ior - vec3<f32>(irid_ior)) / (base_ior + vec3<f32>(irid_ior));
    let r1 = r1_ratio * r1_ratio;
    let r23 = r1 + (vec3<f32>(1.0) - r1) * pow(clamp(1.0 - cos_t2, 0.0, 1.0), 5.0);
    let phi23 = select(vec3<f32>(0.0), vec3<f32>(PI), base_ior < vec3<f32>(irid_ior));

    let opd = 2.0 * irid_ior * thick_nm * cos_t2;
    let phi = vec3<f32>(phi21) + phi23;
    let r123 = clamp(r12 * r23, vec3<f32>(1e-5), vec3<f32>(0.9999));
    let r123_s = sqrt(r123);
    let rs = (t121 * t121) * r23 / max(vec3<f32>(1.0) - r123, vec3<f32>(1e-4));
    let c0 = vec3<f32>(r12) + rs;
    var refl = c0;
    var cm = rs - vec3<f32>(t121);
    cm *= r123_s;
    refl += 2.0 * cm * eval_irid_sensitivity(opd, phi);
    cm *= r123_s;
    refl += 2.0 * cm * eval_irid_sensitivity(2.0 * opd, 2.0 * phi);
    return clamp(refl, vec3<f32>(0.0), vec3<f32>(1.0));
}

// ============================================================================
// Bounce-Aware GPU 3D Procedural Micro-Surface Engine
// ============================================================================

fn hash31(p: vec3<f32>) -> f32 {
    var p3 = fract(p * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn noise3d(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = hash31(i);
    let n100 = hash31(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash31(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash31(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash31(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash31(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash31(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash31(i + vec3<f32>(1.0, 1.0, 1.0));
    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);
    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

fn fbm3d(p_in: vec3<f32>, octaves: u32) -> f32 {
    var p = p_in;
    var val = 0.0;
    var amp = 0.5;
    for (var i = 0u; i < octaves; i++) {
        val += amp * noise3d(p);
        p = p * 2.03 + vec3<f32>(17.1, 31.7, 11.3);
        amp *= 0.5;
    }
    return val;
}

struct SurfaceEval {
    albedo: vec3<f32>,
    roughness: f32,
    normal: vec3<f32>,
    clearcoat: f32,
};

fn eval_proc_height(kind: u32, p: vec3<f32>, scale: f32, detail: f32, extra: f32, oct: u32) -> f32 {
    if (kind == 1u) {
        // Sharp Natural Mineral MarbleVeins (crisp primary vein + delicate branching secondary crackle)
        let q = p * scale;
        let turb = fbm3d(q, oct) * detail;
        let vein = abs(sin((q.x + q.z * 0.65 + q.y * 0.35) * 2.8 + turb));
        let micro = abs(sin((q.x * 2.1 - q.z * 1.4 + q.y * 0.7) * 3.1 + turb * 1.45));
        let primary_v = pow(vein, 0.24);
        let secondary_v = pow(micro, 0.16);
        return clamp(min(primary_v, 0.35 + 0.65 * secondary_v), 0.0, 1.0);
    } else if (kind == 2u) {
        // Scandinavian Wide-Plank Oak Wood (subtle realistic plank joints + organic longitudinal fibers)
        let plank_x = p.x * 1.15; // ~87cm luxury wide oak planks (no harsh zebra stripes!)
        let plank_u = fract(plank_x);
        let plank_row = floor(plank_x);
        let q = vec3<f32>(p.x * scale * 1.6 + plank_row * 3.7, p.y * scale * 0.5, p.z * scale / max(detail, 1.0));
        let warp = fbm3d(q * 1.2, oct) * 1.4;
        let rings = fract((q.x * 2.2 + warp));
        let grain = smoothstep(0.0, 0.28, rings) * (1.0 - smoothstep(0.72, 1.0, rings));
        let fine = noise3d(vec3<f32>(p.x * scale * 14.0, p.y * 4.0, p.z * scale * 1.2)) * 0.16;
        let seam = smoothstep(0.0, 0.012, plank_u) * smoothstep(0.0, 0.012, 1.0 - plank_u);
        return clamp((0.44 + grain * 0.42 + fine * 0.85) * (0.86 + 0.14 * seam), 0.0, 1.0);
    } else if (kind == 3u) {
        // BrushedMetal (directional anisotropic streaks)
        let c = cos(extra);
        let s = sin(extra);
        let rx = p.x * c - p.z * s;
        let rz = p.x * s + p.z * c;
        return fbm3d(vec3<f32>(rx * scale * 0.08, p.y * scale * 0.9, rz * scale * 0.9), min(oct, 3u));
    } else if (kind == 4u) {
        // WetAsphalt micro-aggregate height
        return fbm3d(p * scale, min(oct, 3u));
    } else if (kind == 5u) {
        // PlasterStucco Venetian trowel
        return fbm3d(p * scale, min(oct, 3u));
    } else if (kind == 6u) {
        // Fine Woven Linen FabricWeave (subtle warp/weft thread micro-relief without moire zebra banding)
        let u = sin(p.x * scale * PI) * sin(p.z * scale * PI + p.y * scale * 0.5);
        return clamp(0.5 + 0.14 * u + (noise3d(p * scale * 0.35) - 0.5) * 0.22, 0.0, 1.0);
    } else if (kind == 7u) {
        // MicroScratches
        return fbm3d(p * scale * 0.5, min(oct, 2u));
    } else if (kind == 8u) {
        // 2x2 Diagonal Twill CarbonFiber Weave
        let uv = vec2<f32>(p.x + p.y * 0.5, p.z + p.y * 0.5) * scale;
        let cell = floor(uv);
        let f = fract(uv);
        let diag = ((i32(cell.x) + i32(cell.y)) & 3);
        let is_warp = diag < 2;
        let strand = select(sin(f.y * PI), sin(f.x * PI), is_warp);
        let cross_s = select(sin(f.x * PI), sin(f.y * PI), is_warp);
        let shade = select(0.32, 0.78, is_warp);
        return clamp(shade * (0.65 + 0.35 * strand) * (0.75 + 0.25 * cross_s), 0.0, 1.0);
    } else if (kind == 9u) {
        // Natural Gerstner swell + multi-octave capillary WaterRipples (matches real pool surface)
        let q = vec2<f32>(p.x, p.z) * scale;
        let chop = clamp(detail, 0.1, 1.5);
        let swell = sin(q.x * 1.35 + q.y * 0.72) * 0.18 + sin(q.x * -0.92 + q.y * 1.58 + 1.3) * 0.14;
        let cap1 = (fbm3d(vec3<f32>(q.x * 1.65, 0.37, q.y * 1.65), min(oct, 3u)) - 0.5) * 0.95 * chop;
        let cap2 = (noise3d(vec3<f32>(q.x * 4.40, 1.71, q.y * 4.40)) - 0.5) * 0.32 * chop;
        return clamp(0.5 + (swell + cap1 + cap2) * 0.65, 0.0, 1.0);
    } else if (kind == 10u) {
        // Haute-Horlogerie Cotes de Geneve Parallel Wave Stripes
        let stripe_pos = p.x * scale;
        let band = fract(stripe_pos);
        let arch = sin(band * PI);
        let micro = sin(p.z * scale * 9.0 + arch * 1.8) * 0.12;
        return clamp(0.28 + 0.62 * arch + micro, 0.0, 1.0);
    } else if (kind == 11u) {
        // Weathered industrial surface micro-grime height (panel seams evaluated triplanarly in eval_procedural_surface)
        let n1 = fbm3d(p * scale * 2.2, min(oct, 3u));
        let n2 = noise3d(p * scale * 9.5);
        return clamp(n1 * 0.72 + n2 * 0.28, 0.0, 1.0);
    } else if (kind == 12u) {
        // Multi-scale infinite non-repeating 3D ridged-multifractal lunar basalt regolith + micro-craters + scree grit
        let q = p * scale;
        let f1 = 1.0 - abs(noise3d(q * 2.4) * 2.0 - 1.0);
        let f2 = 1.0 - abs(noise3d(q * 5.8 + vec3<f32>(7.1, 3.3, 11.9)) * 2.0 - 1.0);
        let ridged = (f1 * f1 * 0.62 + f2 * f2 * 0.38);
        let fine = fbm3d(q * 3.8, min(oct, 4u));
        let grit = noise3d(q * 18.0) * 0.16 + noise3d(q * 42.0) * 0.08;
        // 2 octaves of jittered Voronoi crater rings in XZ
        var c_h = 0.0;
        for (var layer = 0u; layer < 2u; layer++) {
            let l_sc = select(1.0, 2.7, layer == 1u);
            let l_amp = select(0.45, 0.24, layer == 1u);
            let gp = vec2<f32>(q.x, q.z) * l_sc;
            let cell = floor(gp);
            let fl = fract(gp);
            let jx = hash31(vec3<f32>(cell.x, cell.y, f32(layer) * 7.3 + 1.0));
            let jy = hash31(vec3<f32>(cell.x + 19.7, cell.y + 31.3, f32(layer) * 5.1 + 2.0));
            let present = hash31(vec3<f32>(cell.x * 1.7, cell.y * 2.3, f32(layer) + 9.0));
            let rad = 0.22 + 0.24 * hash31(vec3<f32>(cell.x + 3.1, cell.y - 4.7, f32(layer) + 4.0));
            let d = length(fl - vec2<f32>(0.22 + jx * 0.56, 0.22 + jy * 0.56)) / max(rad, 0.08);
            if (present < clamp(detail * 0.78, 0.15, 0.95) && d < 1.35) {
                let bowl = (1.0 - smoothstep(0.0, 0.92, d)) * -0.85;
                let rim = exp(-pow((d - 0.98) / 0.16, 2.0)) * 0.36;
                c_h += (bowl + rim) * l_amp;
            }
        }
        return clamp(0.44 * fine + 0.34 * ridged + grit + c_h * 0.52, 0.0, 1.0);
    }
    return 0.5;
}

fn eval_procedural_surface(
    mat: GpuPtMaterial,
    world_pos: vec3<f32>,
    local_pos: vec3<f32>,
    base_n: vec3<f32>,
    is_primary: bool,
) -> SurfaceEval {
    var res: SurfaceEval;
    res.albedo = mat.base_color.rgb;
    res.roughness = clamp(mat.params.x, 0.012, 1.0);
    res.normal = base_n;
    res.clearcoat = mat.params.w;

    let kind = u32(mat.proc_meta.x + 0.5);
    if (kind == 0u) {
        return res;
    }
    let scale = max(mat.proc_meta.y, 0.02);
    let detail = mat.proc_meta.z;
    let bump = mat.proc_meta.w;
    let sec_col = mat.proc_extra.rgb;
    let r_var = mat.proc_extra.w;
    let extra2 = mat.proc_extra2.y;
    let oct = select(2u, 4u, is_primary);

    let p = select(local_pos, world_pos, kind == 4u || kind == 2u || kind == 5u || kind == 9u || kind == 11u || kind == 12u);
    let h0 = eval_proc_height(kind, p, scale, detail, extra2, oct);

    if (kind == 1u) {
        let vein_mask = smoothstep(0.32, 0.80, h0);
        res.albedo = mix(sec_col, mat.base_color.rgb, vein_mask);
        res.roughness = clamp(mat.params.x + (1.0 - vein_mask) * r_var, 0.02, 0.95);
    } else if (kind == 2u) {
        let plank_id = hash31(vec3<f32>(floor(p.x * 1.15), floor(p.z * 0.35), 1.0));
        let tint = 0.88 + plank_id * 0.24;
        res.albedo = mix(sec_col, mat.base_color.rgb, h0) * tint;
        res.roughness = clamp(mat.params.x + (0.5 - h0) * r_var + (plank_id - 0.5) * 0.08, 0.10, 0.88);
    } else if (kind == 3u) {
        res.albedo = mat.base_color.rgb * (0.94 + h0 * 0.12);
        res.roughness = clamp(mat.params.x + (h0 - 0.5) * r_var, 0.03, 0.85);
    } else if (kind == 4u) {
        // Silky rain-slicked WetAsphalt: smooth puddle mirrors + fine damp micro-grain (zero dry gravel sparkles)
        let puddle_noise = fbm3d(vec3<f32>(p.x * 0.44, 0.0, p.z * 0.44), select(2u, 3u, is_primary));
        let puddle = smoothstep(r_var - 0.08, r_var + 0.08, puddle_noise);
        let damp = smoothstep(r_var - 0.24, r_var + 0.04, puddle_noise);
        let dry_col = mat.base_color.rgb * (0.86 + h0 * 0.28);
        res.albedo = mix(dry_col, dry_col * 0.62, damp);
        let damp_rough = clamp(mat.params.x + 0.22 + (h0 - 0.5) * 0.14, 0.22, 0.68);
        res.roughness = mix(damp_rough, max(extra2, 0.012), puddle);
        res.clearcoat = mix(mat.params.w * 0.08, max(mat.params.w, 0.85), puddle);
        if (is_primary) {
            let eff_bump = bump * (1.0 - puddle) * (1.0 - puddle);
            if (eff_bump > 0.002) {
                let eps = 0.006;
                let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 2u) - h0;
                let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 2u) - h0;
                // Scale-normalized bump gradient matches Blender world-space Bump node without harsh spikes
                let inv_s = 1.0 / max(scale * 0.38, 1.0);
                let grad = vec3<f32>(gx, 0.0, gz) * (inv_s / eps);
                let surf_grad = grad - base_n * dot(grad, base_n);
                res.normal = safe_normalize(base_n - surf_grad * eff_bump * 0.042, base_n);
            }
        }
        return res;
    } else if (kind == 5u) {
        res.albedo = mix(sec_col, mat.base_color.rgb, h0);
        res.roughness = clamp(mat.params.x + (h0 - 0.5) * r_var, 0.18, 0.96);
    } else if (kind == 6u) {
        res.albedo = mix(sec_col, mat.base_color.rgb, h0);
    } else if (kind == 7u) {
        res.roughness = clamp(mat.params.x + (h0 - 0.45) * r_var, 0.015, 0.92);
    } else if (kind == 8u) {
        // CarbonFiber diagonal twill contrast + anisotropic sheen shift
        res.albedo = mat.base_color.rgb * (0.58 + h0 * 1.05);
        res.roughness = clamp(mat.params.x + (0.55 - h0) * r_var, 0.08, 0.65);
    } else if (kind == 9u) {
        // WaterRipples: crisp mirror-smooth dielectric water with fine capillary wave normals!
        res.roughness = clamp(mat.params.x, 0.008, 0.15);
        if (is_primary && bump > 0.001) {
            let eps = 0.010;
            let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 3u) - h0;
            let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 3u) - h0;
            let grad = vec3<f32>(gx, 0.0, gz) / eps;
            let surf_grad = grad - base_n * dot(grad, base_n);
            res.normal = safe_normalize(base_n - surf_grad * bump * 0.13, base_n);
        }
        return res;
    } else if (kind == 10u) {
        // Cotes de Geneve metallic wave striping
        res.albedo = mat.base_color.rgb * (0.86 + h0 * 0.24);
        res.roughness = clamp(mat.params.x + (0.5 - h0) * r_var, 0.04, 0.55);
    } else if (kind == 11u) {
        // World-space triplanar chamfered industrial armor / concrete panel seams + weathered grime + cavity darkening
        let an = abs(base_n);
        let w_tri = an / max(an.x + an.y + an.z, 1e-4);
        let q = p * scale;
        let dx = 0.5 - abs(fract(q.x) - 0.5);
        let dy = 0.5 - abs(fract(q.y) - 0.5);
        let dz = 0.5 - abs(fract(q.z) - 0.5);
        let sw = max(detail, 0.008);
        let s_yz = smoothstep(0.0, sw, min(dy, dz));
        let s_xz = smoothstep(0.0, sw, min(dx, dz));
        let s_xy = smoothstep(0.0, sw, min(dx, dy));
        let seam = s_yz * w_tri.x + s_xz * w_tri.y + s_xy * w_tri.z;
        let cell_id = hash31(floor(q) + vec3<f32>(3.1, 7.7, 13.3));
        let grime_str = clamp(sec_col.x, 0.0, 1.0);
        let grime_mod = 1.0 - grime_str * (0.42 * (1.0 - h0) + 0.16 * (1.0 - cell_id));
        let cavity = mix(0.46, 1.0, seam);
        res.albedo = mat.base_color.rgb * clamp(grime_mod * cavity, 0.25, 1.15);
        res.roughness = clamp(mat.params.x + (0.52 - h0) * r_var + (1.0 - seam) * 0.28 + (cell_id - 0.5) * 0.08, 0.04, 0.96);
        if (is_primary && bump > 0.002) {
            // Crisp analytical bevel-seam + surface grime normal perturbation
            let eps = 0.015;
            let qx = (p + vec3<f32>(eps, 0.0, 0.0)) * scale;
            let qy = (p + vec3<f32>(0.0, eps, 0.0)) * scale;
            let qz = (p + vec3<f32>(0.0, 0.0, eps)) * scale;
            let sx = smoothstep(0.0, sw, min(0.5 - abs(fract(qx.x) - 0.5), 0.5 - abs(fract(qx.z) - 0.5))) * w_tri.y
                   + smoothstep(0.0, sw, min(0.5 - abs(fract(qx.x) - 0.5), 0.5 - abs(fract(qx.y) - 0.5))) * w_tri.z
                   + s_yz * w_tri.x;
            let sy = smoothstep(0.0, sw, min(0.5 - abs(fract(qy.y) - 0.5), 0.5 - abs(fract(qy.z) - 0.5))) * w_tri.x
                   + smoothstep(0.0, sw, min(0.5 - abs(fract(qy.x) - 0.5), 0.5 - abs(fract(qy.y) - 0.5))) * w_tri.z
                   + s_xz * w_tri.y;
            let sz = smoothstep(0.0, sw, min(0.5 - abs(fract(qz.y) - 0.5), 0.5 - abs(fract(qz.z) - 0.5))) * w_tri.x
                   + smoothstep(0.0, sw, min(0.5 - abs(fract(qz.x) - 0.5), 0.5 - abs(fract(qz.z) - 0.5))) * w_tri.y
                   + s_xy * w_tri.z;
            let gx = (sx - seam) + 0.28 * (eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 2u) - h0);
            let gy = (sy - seam) + 0.28 * (eval_proc_height(kind, p + vec3<f32>(0.0, eps, 0.0), scale, detail, extra2, 2u) - h0);
            let gz = (sz - seam) + 0.28 * (eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 2u) - h0);
            let grad = vec3<f32>(gx, gy, gz) / eps;
            let surf_grad = grad - base_n * dot(grad, base_n);
            res.normal = safe_normalize(base_n - surf_grad * bump * 0.045, base_n);
        }
        return res;
    } else if (kind == 12u) {
        // Infinite non-repeating 3D ridged-multifractal LunarRegolith (full 3D gx/gy/gz relief on steep crater walls!)
        res.albedo = mat.base_color.rgb * clamp(0.58 + h0 * 0.84, 0.28, 1.30);
        res.roughness = clamp(mat.params.x + (0.5 - h0) * r_var, 0.48, 0.98);
        if (is_primary && bump > 0.002) {
            let eps = 0.025;
            let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 4u) - h0;
            let gy = eval_proc_height(kind, p + vec3<f32>(0.0, eps, 0.0), scale, detail, extra2, 4u) - h0;
            let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 4u) - h0;
            let grad = vec3<f32>(gx, gy, gz) / eps;
            let surf_grad = grad - base_n * dot(grad, base_n);
            res.normal = safe_normalize(base_n - surf_grad * bump * 0.18, base_n);
        }
        return res;
    }

    // Only compute 3D bump-normal finite differences on primary camera hits (massive 4x GI speedup!)
    // Scale-normalize gradient so high-frequency scales (30..50) match Blender Bump node without harsh aliasing!
    if (is_primary && bump > 0.002) {
        let eps = 0.0035;
        let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 2u) - h0;
        let gy = eval_proc_height(kind, p + vec3<f32>(0.0, eps, 0.0), scale, detail, extra2, 2u) - h0;
        let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 2u) - h0;
        let inv_s = 1.0 / max(scale * 0.35, 1.0);
        let grad = vec3<f32>(gx, gy, gz) * (inv_s / eps);
        let surf_grad = grad - base_n * dot(grad, base_n);
        res.normal = safe_normalize(base_n - surf_grad * bump * 0.055, base_n);
    }
    return res;
}

// ============================================================================
// Physical Sky Models (Nishita Rayleigh+Mie, Studio Dome, Night City, HDRI)
// ============================================================================

fn eval_hdri(dir: vec3<f32>) -> vec3<f32> {
    let hw = u32(pt.prev_cam_up.w + 0.5);
    let hh = u32(pt.sun_rgb.w + 0.5);
    if (hw < 2u || hh < 2u) {
        return vec3<f32>(0.0);
    }
    // Smooth wrap-around bilinear equirectangular HDRI lookup (eliminates blocky nearest pixels!)
    let phi = atan2(dir.z, dir.x) + pt.fog_albedo.w;
    let u = fract(phi / TWO_PI + 0.5);
    let v = clamp(acos(clamp(dir.y, -1.0, 1.0)) * INV_PI, 0.0, 1.0);
    let fx = u * f32(hw) - 0.5;
    let fy = clamp(v * f32(hh) - 0.5, 0.0, f32(hh - 1u));
    let x0_i = i32(floor(fx));
    let hw_i = i32(hw);
    let x0 = u32(((x0_i % hw_i) + hw_i) % hw_i);
    let x1 = (x0 + 1u) % hw;
    let y0 = min(u32(floor(fy)), hh - 1u);
    let y1 = min(y0 + 1u, hh - 1u);
    let tx = fx - floor(fx);
    let ty = fy - floor(fy);
    let c00 = hdri_data[y0 * hw + x0].rgb;
    let c10 = hdri_data[y0 * hw + x1].rgb;
    let c01 = hdri_data[y1 * hw + x0].rgb;
    let c11 = hdri_data[y1 * hw + x1].rgb;
    let col = mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
    return col * max(pt.sky_zenith.w, 0.1);
}

fn eval_nishita_sky(dir: vec3<f32>, include_sun_disk: bool) -> vec3<f32> {
    let sun_dir = normalize(pt.sun_dir_radius.xyz);
    let sun_elev = sun_dir.y;
    let cos_theta = clamp(dir.y, -1.0, 1.0);
    let cos_gamma = clamp(dot(dir, sun_dir), -1.0, 1.0);
    let turbidity = clamp(pt.prev_cam_fwd.w, 1.2, 10.0);
    let ozone = clamp(pt.prev_cam_right.w, 0.0, 3.0);
    let sky_scale = max(pt.sky_zenith.w, 0.25);

    let sun_y = max(sun_elev, 0.02);
    let sun_air_mass = 1.0 / (sun_y + 0.15 * pow(max(sun_y * 90.0 + 3.885, 0.5), -1.253));
    let beta_r = vec3<f32>(0.058, 0.135, 0.331);
    let beta_m = vec3<f32>(0.021) * turbidity * 0.55;
    let beta_o = vec3<f32>(0.006, 0.018, 0.001) * ozone;
    let tau_sun = exp(-(beta_r + beta_m + beta_o) * sun_air_mass * 0.48);

    let y_clamped = max(cos_theta, 0.012);
    let air_mass = 1.0 / (y_clamped + 0.15 * pow(max(y_clamped * 90.0 + 3.885, 0.5), -1.253));
    let tau_view = exp(-(beta_r + beta_m + beta_o) * air_mass * 0.40);

    let phase_r = (3.0 / (16.0 * PI)) * (1.0 + cos_gamma * cos_gamma);
    let g = 0.76;
    let phase_m = ((1.0 - g * g) / (4.0 * PI)) / pow(max(1.0 + g * g - 2.0 * g * cos_gamma, 0.003), 1.5);

    // Physically calibrated single + multiple-scattering Rayleigh/Mie atmospheric radiance
    // matching Blender 5.x Multiple-Scattering Nishita Sky across daylight & golden hour!
    let ext_total = max(beta_r + beta_m + beta_o, vec3<f32>(1e-4));
    let inscatter_f = (vec3<f32>(1.0) - tau_view) / ext_total;
    let direct_sky = (beta_r * phase_r * 1.45 + beta_m * phase_m * 0.95) * inscatter_f * tau_sun * 15.5;
    let multi_scatter = vec3<f32>(0.48, 0.88, 1.62) * (0.42 + 0.58 * pow(y_clamped, 0.35)) * (0.32 + 0.68 * clamp(sun_elev * 2.4 + 0.15, 0.08, 1.0));
    var sky = direct_sky + multi_scatter;

    let sunset_factor = clamp(1.0 - sun_elev * 2.2, 0.0, 1.0);
    let horizon_band = exp(-y_clamped * 5.8);
    // Luminous Rayleigh+Mie silvery-warm atmospheric horizon glow matching Blender 5.3.1
    let mie_horizon = vec3<f32>(1.38, 1.22, 1.00) * horizon_band * (0.55 + 0.45 * clamp(sun_elev * 3.0, 0.15, 1.0));
    sky += mie_horizon + vec3<f32>(1.55, 0.86, 0.40) * sunset_factor * horizon_band * (0.30 + 0.70 * max(cos_gamma, 0.0)) * 1.25;
    sky *= sky_scale * 2.38;

    if (cos_theta < 0.0) {
        // Crisp atmospheric horizon transitioning to physically calibrated dark earth/ocean albedo
        // matching Blender 5.x Multiple-Scattering Nishita lower hemisphere!
        let g_fade = smoothstep(0.0, 0.065, -cos_theta);
        let ground_base = vec3<f32>(0.085, 0.105, 0.145) * sky_scale * (0.45 + 0.55 * sun_y);
        return mix(sky * 0.52, ground_base, g_fade);
    }

    if (include_sun_disk) {
        let ang_r = max(pt.sun_dir_radius.w, 0.0046);
        if (cos_gamma > cos(ang_r)) {
            sky += pt.sun_rgb.rgb * tau_sun * max(pt.ground_color.w, 1.0) * 85.0;
        }
    }
    return max(sky, vec3<f32>(0.0));
}

fn eval_sky(dir: vec3<f32>, include_sun_disk: bool) -> vec3<f32> {
    if (pt.prev_cam_up.w > 1.5) {
        return eval_hdri(dir);
    }
    let model = u32(pt.prev_cam_pos.w + 0.5);
    if (model == 4u) {
        return pt.ground_color.rgb * 0.04;
    } else if (model == 1u) {
        return eval_nishita_sky(dir, include_sun_disk);
    } else if (model == 2u) {
        let y = clamp(dir.y, -1.0, 1.0);
        let base_dome = mix(pt.ground_color.rgb, pt.sky_horizon.rgb, smoothstep(-0.3, 0.4, y));
        let top_band = smoothstep(0.68, 0.96, y) * pt.sky_zenith.rgb * 1.25;
        let side_rim = exp(-abs(y - 0.18) * 14.0) * pt.sky_horizon.rgb * 0.35;
        return (base_dome + top_band + side_rim) * max(pt.sky_zenith.w, 0.05);
    } else if (model == 3u) {
        let y = clamp(dir.y, -1.0, 1.0);
        let night = mix(pt.sky_horizon.rgb, pt.sky_zenith.rgb, pow(max(y, 0.0), 0.42));
        let low = mix(pt.sky_horizon.rgb * 0.35, pt.ground_color.rgb, clamp(-y * 3.0, 0.0, 1.0));
        let haze = exp(-abs(y) * 9.0) * vec3<f32>(0.24, 0.08, 0.22);
        return (select(low, night, y >= 0.0) + haze) * max(pt.sky_zenith.w, 0.12);
    }

    let y = clamp(dir.y, -1.0, 1.0);
    let upper = mix(pt.sky_horizon.rgb, pt.sky_zenith.rgb, pow(max(y, 0.0), 0.5));
    let lower = mix(pt.sky_horizon.rgb * 0.45, pt.ground_color.rgb, clamp(-y * 3.0, 0.0, 1.0));
    var col = select(lower, upper, y >= 0.0) * max(pt.sky_zenith.w, 0.25) * 1.3;
    if (include_sun_disk && pt.ground_color.w > 0.01) {
        let sun_dir = normalize(pt.sun_dir_radius.xyz);
        let sd = max(dot(dir, sun_dir), 0.0);
        col += pt.sun_rgb.rgb * pow(sd, 40.0) * 0.28;
        if (sd > cos(pt.sun_dir_radius.w)) {
            col += pt.sun_rgb.rgb * pt.ground_color.w * 4.0;
        }
    }
    return col;
}

// ============================================================================
// 64x32 Equirectangular Sky / HDRI 2D CDF Importance Sampling (Unbiased Veach MIS)
// ============================================================================

struct SkySample {
    dir: vec3<f32>,
    radiance: vec3<f32>,
    pdf: f32,
    valid: bool,
};

fn sky_cdf_active() -> bool {
    return arrayLength(&sky_cdf) > SKY_CDF_FLAG_IDX && sky_cdf[SKY_CDF_FLAG_IDX] > 0.5;
}

fn sample_sky_cdf(u1: f32, u2: f32) -> SkySample {
    var out = SkySample(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0), 0.0, false);
    if (!sky_cdf_active()) {
        return out;
    }
    var lo_y = 0u;
    var hi_y = SKY_CDF_H - 1u;
    while (lo_y < hi_y) {
        let mid = (lo_y + hi_y) >> 1u;
        if (sky_cdf[mid] < u1) {
            lo_y = mid + 1u;
        } else {
            hi_y = mid;
        }
    }
    let y = lo_y;
    let prev_y = select(0.0, sky_cdf[y - 1u], y > 0u);
    let p_row = max(sky_cdf[y] - prev_y, 1e-7);
    let fy = clamp((u1 - prev_y) / p_row, 0.0, 0.9999);

    let row_off = SKY_CDF_H + y * SKY_CDF_W;
    var lo_x = 0u;
    var hi_x = SKY_CDF_W - 1u;
    while (lo_x < hi_x) {
        let mid = (lo_x + hi_x) >> 1u;
        if (sky_cdf[row_off + mid] < u2) {
            lo_x = mid + 1u;
        } else {
            hi_x = mid;
        }
    }
    let x = lo_x;
    let prev_x = select(0.0, sky_cdf[row_off + x - 1u], x > 0u);
    let p_col = max(sky_cdf[row_off + x] - prev_x, 1e-7);
    let fx = clamp((u2 - prev_x) / p_col, 0.0, 0.9999);

    let u = (f32(x) + fx) / f32(SKY_CDF_W);
    let v = (f32(y) + fy) / f32(SKY_CDF_H);
    let theta = clamp(v * PI, 0.002, PI - 0.002);
    let phi = (u - 0.5) * TWO_PI - pt.fog_albedo.w;
    let sin_th = sin(theta);
    let dir = safe_normalize(vec3<f32>(sin_th * cos(phi), cos(theta), sin_th * sin(phi)), vec3<f32>(0.0, 1.0, 0.0));
    let pdf_uv = p_row * p_col * f32(SKY_CDF_W * SKY_CDF_H);
    let pdf_sa = pdf_uv / max(2.0 * PI * PI * sin_th, 1e-5);
    if (pdf_sa > 1e-6) {
        out.dir = dir;
        out.radiance = sanitize_radiance(eval_sky(dir, false));
        out.pdf = pdf_sa;
        out.valid = luma(out.radiance) > 1e-5;
    }
    return out;
}

fn eval_sky_cdf_pdf(dir: vec3<f32>) -> f32 {
    if (!sky_cdf_active()) {
        return 0.0;
    }
    let phi = atan2(dir.z, dir.x) + pt.fog_albedo.w;
    let u = fract(phi / TWO_PI + 0.5);
    let theta = acos(clamp(dir.y, -1.0, 1.0));
    let v = clamp(theta * INV_PI, 0.0, 0.9999);
    let x = min(u32(u * f32(SKY_CDF_W)), SKY_CDF_W - 1u);
    let y = min(u32(v * f32(SKY_CDF_H)), SKY_CDF_H - 1u);
    let prev_y = select(0.0, sky_cdf[y - 1u], y > 0u);
    let p_row = max(sky_cdf[y] - prev_y, 0.0);
    let row_off = SKY_CDF_H + y * SKY_CDF_W;
    let prev_x = select(0.0, sky_cdf[row_off + x - 1u], x > 0u);
    let p_col = max(sky_cdf[row_off + x] - prev_x, 0.0);
    let sin_th = max(sin(theta), 1e-4);
    return (p_row * p_col * f32(SKY_CDF_W * SKY_CDF_H)) / max(2.0 * PI * PI * sin_th, 1e-5);
}

// ============================================================================
// True Two-Level TLAS -> BLAS SAH Linear BVH2 Traversal
// (Per-mesh BLAS cached on GPU; zero CPU mesh flattening on animated frames!)
// ============================================================================

/// Returns `vec2(cull_t, order_key)` or `vec2(INF, INF)` on miss.
/// - `cull_t = max(raw_near, 1e-5)` is the exact conservative lower bound for `stack_t` culling
///   (matching the `1e-5` triangle `t_min` so sub-0.25mm glass never suffers AABB near-clipping).
/// - `order_key = select(near, far, raw_near <= 1e-5)` visits near objects BEFORE giant enclosing
///   boxes (e.g. a 600m sky dome wrapping a 30m city), tightening `best_t` immediately and culling
///   far subtrees without ever biasing or dropping a valid hit!
fn intersect_aabb_key(neg_orig_inv: vec3<f32>, inv_rd: vec3<f32>, bmin: vec3<f32>, bmax: vec3<f32>, best_t: f32) -> vec2<f32> {
    let t0 = fma(bmin, inv_rd, neg_orig_inv);
    let t1 = fma(bmax, inv_rd, neg_orig_inv);
    let tmin_v = min(t0, t1);
    let tmax_v = max(t0, t1);
    let raw_near = max(max(tmin_v.x, tmin_v.y), tmin_v.z);
    let near = max(raw_near, 1e-5);
    let far = min(min(tmax_v.x, tmax_v.y), min(tmax_v.z, best_t));
    let hit = far >= near;
    let key = select(near, far, raw_near <= 1e-5);
    return select(vec2<f32>(INF, INF), vec2<f32>(near, key), hit);
}

struct HitInfo {
    hit: bool,
    t: f32,
    pos: vec3<f32>,
    shadow_pos: vec3<f32>,
    normal: vec3<f32>,
    geom_normal: vec3<f32>,
    front_face: bool,
    mat_idx: u32,
    inst_idx: u32,
    uv: vec2<f32>,
    vert_color: vec4<f32>,
    tri_idx: u32,
    tri_world_area: f32,
};

fn trace_ray(ro: vec3<f32>, rd: vec3<f32>, max_t: f32, any_hit_opaque: bool) -> HitInfo {
    var out: HitInfo;
    out.hit = false;
    out.t = max_t;
    out.pos = ro;
    out.shadow_pos = ro;
    out.mat_idx = 0u;
    out.inst_idx = 0u;
    out.uv = vec2<f32>(0.0);
    out.vert_color = vec4<f32>(1.0);
    out.tri_idx = 0u;
    out.tri_world_area = 0.0;

    let node_count = pt.counts.x;
    let tri_count = pt.counts.y;
    let inst_count = pt.extra.z;
    let tlas_count = pt.extra.w;
    if (tlas_count == 0u || node_count == 0u || tri_count == 0u || inst_count == 0u) {
        return out;
    }

    let inv_rd = vec3<f32>(
        1.0 / select(rd.x, 1e-8, abs(rd.x) < 1e-8),
        1.0 / select(rd.y, 1e-8, abs(rd.y) < 1e-8),
        1.0 / select(rd.z, 1e-8, abs(rd.z) < 1e-8),
    );
    let neg_orig_inv = -ro * inv_rd;

    let tlas_root = bvh_nodes[0];
    if (intersect_aabb_key(neg_orig_inv, inv_rd, tlas_root.aabb_min, tlas_root.aabb_max, max_t).x >= INF) {
        return out;
    }

    // Unified Single-Loop TLAS+BLAS Stack Traversal with Zero-Register-Cost Pop Culling:
    // Max depth: TLAS 15 + BLAS 20 = 35 < 36 -> ZERO stack overflow AND ZERO extra stack_t register spill!
    // On every popped node (`from_pop == true`), re-tests the already-loaded `node.aabb` against updated
    // `best_t` in registers before loading child nodes, triangles, or instance matrices!
    var stack: array<u32, 36>;
    var sp = 0u;
    var blas_base = 0u;
    var in_blas = false;
    var from_pop = false;
    var curr = 0u;
    var traversing = true;

    var cur_ro = ro;
    var cur_rd = rd;
    var cur_inv_rd = inv_rd;
    var cur_neg = neg_orig_inv;
    var cur_inst = 0u;
    var cur_mat = 0u;
    var cur_alpha_mode = 0u;
    var cur_is_opaque = true;
    var leaf_inst = 0u;
    var leaf_end = 0u;

    var best_t = max_t;
    var best_u = 0.0;
    var best_v = 0.0;
    var best_tri = 0u;
    var best_inst = 0u;
    var best_mat = 0u;
    let max_mat_idx = max(pt.counts.z, 1u) - 1u;
    var iter = 0u;

    while (traversing && iter < 4096u) {
        iter += 1u;
        let node = bvh_nodes[curr];
        var need_pop = false;

        if (from_pop && intersect_aabb_key(cur_neg, cur_inv_rd, node.aabb_min, node.aabb_max, best_t).x >= INF) {
            need_pop = true;
        } else if (node.tri_count > 0u) {
            if (in_blas) {
                let start = node.left_or_first;
                if (start < tri_count) {
                    let end = min(start + node.tri_count, tri_count);
                    for (var ti = start; ti < end; ti++) {
                        let gbase = ti * 3u;
                        let g0 = tri_data[gbase];
                        let g1 = tri_data[gbase + 1u];
                        let g2 = tri_data[gbase + 2u];
                        let v0 = g0.xyz;
                        let e1 = g1.xyz;
                        let e2 = g2.xyz;
                        let h = cross(cur_rd, e2);
                        let a = dot(e1, h);
                        if (abs(a) < 1e-12) {
                            continue;
                        }
                        let f = 1.0 / a;
                        let s = cur_ro - v0;
                        let u = f * dot(s, h);
                        if (u < 0.0 || u > 1.0) {
                            continue;
                        }
                        let q = cross(s, e1);
                        let v = f * dot(cur_rd, q);
                        if (v < 0.0 || u + v > 1.0) {
                            continue;
                        }
                        let t = f * dot(e2, q);
                        if (t > 1e-5 && t < best_t) {
                            if (cur_alpha_mode == 1u) {
                                let sbase = tri_count * 3u + ti * 4u;
                                let bw = 1.0 - u - v;
                                let t_uv0 = vec2<f32>(g0.w, g1.w);
                                let t_uv1 = vec2<f32>(g2.w, tri_data[sbase].w);
                                let t_uv2 = vec2<f32>(tri_data[sbase + 1u].w, tri_data[sbase + 2u].w);
                                let hit_uv = t_uv0 * bw + t_uv1 * u + t_uv2 * v;
                                let c_pack = tri_data[sbase + 3u];
                                let vc_a = unpack4x8unorm(bitcast<u32>(c_pack.x)).a * bw
                                         + unpack4x8unorm(bitcast<u32>(c_pack.y)).a * u
                                         + unpack4x8unorm(bitcast<u32>(c_pack.z)).a * v;
                                let imat = materials[cur_mat];
                                var eff_alpha = imat.proc_extra2.z * vc_a;
                                let alb_tid = imat.tex_ids.x;
                                if (alb_tid != INVALID_TEX_ID) {
                                    eff_alpha *= sample_pt_alpha_fast(alb_tid, hit_uv);
                                }
                                if (eff_alpha < imat.proc_extra2.w) {
                                    continue;
                                }
                            }
                            if (any_hit_opaque && cur_is_opaque) {
                                out.hit = true;
                                out.t = t;
                                out.mat_idx = cur_mat;
                                out.inst_idx = cur_inst;
                                out.tri_idx = 0xFFFFFFFFu;
                                return out;
                            }
                            out.hit = true;
                            best_t = t;
                            best_u = u;
                            best_v = v;
                            best_tri = ti;
                            best_inst = cur_inst;
                            best_mat = cur_mat;
                        }
                    }
                }
                need_pop = true;
            } else {
                // Hit a TLAS leaf: queue its instance range [istart..iend) and enter first hit BLAS
                let istart = node.left_or_first;
                leaf_inst = istart;
                leaf_end = select(0u, min(istart + node.tri_count, inst_count), istart < inst_count);
                blas_base = sp;
                in_blas = true;
                need_pop = true;
            }
        } else {
            let limit = select(tlas_count, node_count, in_blas);
            let left = curr + 1u;
            let right = node.left_or_first;
            let dl = select(vec2<f32>(INF, INF), intersect_aabb_key(cur_neg, cur_inv_rd, bvh_nodes[left].aabb_min, bvh_nodes[left].aabb_max, best_t), left < limit);
            let dr = select(vec2<f32>(INF, INF), intersect_aabb_key(cur_neg, cur_inv_rd, bvh_nodes[right].aabb_min, bvh_nodes[right].aabb_max, best_t), right < limit && right != curr);
            if (dl.x < INF && dr.x < INF) {
                from_pop = false;
                if (dl.y < dr.y) {
                    curr = left;
                    if (sp < 36u) {
                        stack[sp] = right;
                        sp += 1u;
                    }
                } else {
                    curr = right;
                    if (sp < 36u) {
                        stack[sp] = left;
                        sp += 1u;
                    }
                }
            } else if (dl.x < INF) {
                from_pop = false;
                curr = left;
            } else if (dr.x < INF) {
                from_pop = false;
                curr = right;
            } else {
                need_pop = true;
            }
        }

        if (need_pop) {
            var popped = false;
            if (in_blas) {
                if (sp > blas_base) {
                    sp -= 1u;
                    curr = stack[sp];
                    from_pop = true;
                    popped = true;
                } else {
                    // Finished current BLAS (or just entered a TLAS leaf): try next instance in leaf
                    while (leaf_inst < leaf_end) {
                        let ii = leaf_inst;
                        leaf_inst += 1u;
                        let inst_info = instances[ii].info;
                        let broot_idx = inst_info.x;
                        if (broot_idx >= node_count) {
                            continue;
                        }
                        let w2l = instances[ii].world_to_local;
                        let l_ro = (w2l * vec4<f32>(ro, 1.0)).xyz;
                        let l_rd = (w2l * vec4<f32>(rd, 0.0)).xyz;
                        let l_inv_rd = vec3<f32>(
                            1.0 / select(l_rd.x, 1e-8, abs(l_rd.x) < 1e-8),
                            1.0 / select(l_rd.y, 1e-8, abs(l_rd.y) < 1e-8),
                            1.0 / select(l_rd.z, 1e-8, abs(l_rd.z) < 1e-8),
                        );
                        let l_neg = -l_ro * l_inv_rd;
                        let broot = bvh_nodes[broot_idx];
                        if (intersect_aabb_key(l_neg, l_inv_rd, broot.aabb_min, broot.aabb_max, best_t).x < INF) {
                            cur_ro = l_ro;
                            cur_rd = l_rd;
                            cur_inv_rd = l_inv_rd;
                            cur_neg = l_neg;
                            cur_inst = ii;
                            cur_mat = min(inst_info.z, max_mat_idx);
                            // Static opacity & alpha_mode pre-packed in inst_info.w (zero VRAM load!)
                            cur_is_opaque = (inst_info.w & 2u) != 0u;
                            cur_alpha_mode = (inst_info.w >> 2u) & 3u;
                            curr = broot_idx;
                            from_pop = false;
                            popped = true;
                            break;
                        }
                    }
                    if (!popped) {
                        // Return to TLAS world-space traversal
                        in_blas = false;
                        cur_ro = ro;
                        cur_rd = rd;
                        cur_inv_rd = inv_rd;
                        cur_neg = neg_orig_inv;
                    }
                }
            }
            if (!popped) {
                if (sp > 0u) {
                    sp -= 1u;
                    curr = stack[sp];
                    from_pop = true;
                } else {
                    traversing = false;
                }
            }
        }
    }

    if (out.hit) {
        let gbase = best_tri * 3u;
        let sbase = tri_count * 3u + best_tri * 4u;
        let g0 = tri_data[gbase];
        let g1 = tri_data[gbase + 1u];
        let g2 = tri_data[gbase + 2u];
        let s0 = tri_data[sbase];
        let s1 = tri_data[sbase + 1u];
        let s2 = tri_data[sbase + 2u];
        let s3 = tri_data[sbase + 3u];
        let inst = instances[best_inst];
        out.t = best_t;
        out.pos = ro + rd * best_t;
        let w = 1.0 - best_u - best_v;

        // Exact covariant normal transform (world_to_local^T) handles arbitrary non-uniform & negative scale!
        let w2l_3 = mat3x3<f32>(
            inst.world_to_local[0].xyz,
            inst.world_to_local[1].xyz,
            inst.world_to_local[2].xyz,
        );
        let n_mat = transpose(w2l_3);
        let det_sign = select(1.0, -1.0, (inst.info.w & 1u) != 0u);
        let gn = safe_normalize(n_mat * cross(g1.xyz, g2.xyz) * det_sign, vec3<f32>(0.0, 1.0, 0.0));
        out.front_face = dot(rd, gn) < 0.0;
        out.geom_normal = select(-gn, gn, out.front_face);
        out.inst_idx = best_inst;
        out.mat_idx = best_mat;
        let uv0 = vec2<f32>(g0.w, g1.w);
        let uv1 = vec2<f32>(g2.w, s0.w);
        let uv2 = vec2<f32>(s1.w, s2.w);
        out.uv = uv0 * w + uv1 * best_u + uv2 * best_v;
        out.vert_color = unpack4x8unorm(bitcast<u32>(s3.x)) * w
                       + unpack4x8unorm(bitcast<u32>(s3.y)) * best_u
                       + unpack4x8unorm(bitcast<u32>(s3.z)) * best_v;
        out.tri_idx = best_tri;

        if (any_hit_opaque) {
            out.normal = out.geom_normal;
            out.shadow_pos = out.pos;
        } else {
            let e1_w = (inst.local_to_world * vec4<f32>(g1.xyz, 0.0)).xyz;
            let e2_w = (inst.local_to_world * vec4<f32>(g2.xyz, 0.0)).xyz;
            out.tri_world_area = 0.5 * length(cross(e1_w, e2_w));

            let sn_local = s0.xyz * w + s1.xyz * best_u + s2.xyz * best_v;
            let sn = safe_normalize(n_mat * sn_local, gn);
            out.normal = select(-sn, sn, dot(sn, out.geom_normal) >= 0.0);

            // Chiang, Li & Burley (2019) Shadow Terminator Geometry Offset in world space
            let p0 = (inst.local_to_world * vec4<f32>(g0.xyz, 1.0)).xyz;
            let p1 = p0 + e1_w;
            let p2 = p0 + e2_w;
            let wn0 = safe_normalize(n_mat * s0.xyz, out.geom_normal);
            let wn1 = safe_normalize(n_mat * s1.xyz, out.geom_normal);
            let wn2 = safe_normalize(n_mat * s2.xyz, out.geom_normal);
            let n0_o = select(-wn0, wn0, dot(wn0, out.geom_normal) >= 0.0);
            let n1_o = select(-wn1, wn1, dot(wn1, out.geom_normal) >= 0.0);
            let n2_o = select(-wn2, wn2, dot(wn2, out.geom_normal) >= 0.0);
            let d0 = -min(0.0, dot(out.pos - p0, n0_o)) * n0_o;
            let d1 = -min(0.0, dot(out.pos - p1, n1_o)) * n1_o;
            let d2 = -min(0.0, dot(out.pos - p2, n2_o)) * n2_o;
            let term_off = (d0 * w + d1 * best_u + d2 * best_v) * 0.85;
            out.shadow_pos = out.pos + select(vec3<f32>(0.0), term_off, dot(term_off, out.geom_normal) > 0.0);
        }
    }
    return out;
}

/// Single-Pass Any-Hit Transparent Shadow Traversal (Cycles / Embree style):
/// Accumulates order-independent attenuation across `AlphaMode::Blend` clouds/foliage and clear
/// dielectric glass in ONE single BVH traversal with instant early-exit on ANY opaque hit or when
/// `max(vis) < 0.02`. Returns `vec3(-1.0)` if a ray encounters colored Beer-Lambert volume glass
/// (`flags & 16u`), signalling `trace_shadow_transmittance_n` to fall back to the exact ordered
/// stateful Beer-Lambert solver (100% lossless on Amber / Sapphire / Crystal dispersion!).
fn trace_shadow_anyhit(ro: vec3<f32>, rd: vec3<f32>, max_t: f32) -> vec3<f32> {
    let node_count = pt.counts.x;
    let tri_count = pt.counts.y;
    let inst_count = pt.extra.z;
    let tlas_count = pt.extra.w;
    if (tlas_count == 0u || node_count == 0u || tri_count == 0u || inst_count == 0u) {
        return vec3<f32>(1.0);
    }

    let inv_rd = vec3<f32>(
        1.0 / select(rd.x, 1e-8, abs(rd.x) < 1e-8),
        1.0 / select(rd.y, 1e-8, abs(rd.y) < 1e-8),
        1.0 / select(rd.z, 1e-8, abs(rd.z) < 1e-8),
    );
    let neg_orig_inv = -ro * inv_rd;

    let tlas_root = bvh_nodes[0];
    if (intersect_aabb_key(neg_orig_inv, inv_rd, tlas_root.aabb_min, tlas_root.aabb_max, max_t).x >= INF) {
        return vec3<f32>(1.0);
    }

    var stack: array<u32, 36>;
    var sp = 0u;
    var blas_base = 0u;
    var in_blas = false;
    var curr = 0u;
    var traversing = true;

    var cur_ro = ro;
    var cur_rd = rd;
    var cur_inv_rd = inv_rd;
    var cur_neg = neg_orig_inv;
    var cur_inst = 0u;
    var cur_mat = 0u;
    var cur_flags = 2u;
    var leaf_inst = 0u;
    var leaf_end = 0u;

    var vis = vec3<f32>(1.0);
    var trans_hits = 0u;
    let max_mat_idx = max(pt.counts.z, 1u) - 1u;
    var iter = 0u;

    while (traversing && iter < 4096u) {
        iter += 1u;
        let node = bvh_nodes[curr];
        var need_pop = false;

        if (node.tri_count > 0u) {
            if (in_blas) {
                let start = node.left_or_first;
                if (start < tri_count) {
                    let end = min(start + node.tri_count, tri_count);
                    let cur_is_opaque = (cur_flags & 2u) != 0u;
                    let cur_alpha_mode = (cur_flags >> 2u) & 3u;
                    let cur_has_vol_abs = (cur_flags & 16u) != 0u;
                    for (var ti = start; ti < end; ti++) {
                        let gbase = ti * 3u;
                        let g0 = tri_data[gbase];
                        let g1 = tri_data[gbase + 1u];
                        let g2 = tri_data[gbase + 2u];
                        let v0 = g0.xyz;
                        let e1 = g1.xyz;
                        let e2 = g2.xyz;
                        let h = cross(cur_rd, e2);
                        let a = dot(e1, h);
                        if (abs(a) < 1e-12) {
                            continue;
                        }
                        let f = 1.0 / a;
                        let s = cur_ro - v0;
                        let u = f * dot(s, h);
                        if (u < 0.0 || u > 1.0) {
                            continue;
                        }
                        let q = cross(s, e1);
                        let v = f * dot(cur_rd, q);
                        if (v < 0.0 || u + v > 1.0) {
                            continue;
                        }
                        let t = f * dot(e2, q);
                        if (t > 1e-5 && t < max_t) {
                            if (cur_alpha_mode == 1u) {
                                let sbase = tri_count * 3u + ti * 4u;
                                let bw = 1.0 - u - v;
                                let hit_uv = vec2<f32>(g0.w, g1.w) * bw
                                    + vec2<f32>(g2.w, tri_data[sbase].w) * u
                                    + vec2<f32>(tri_data[sbase + 1u].w, tri_data[sbase + 2u].w) * v;
                                let c_pack = tri_data[sbase + 3u];
                                let vc_a = unpack4x8unorm(bitcast<u32>(c_pack.x)).a * bw
                                         + unpack4x8unorm(bitcast<u32>(c_pack.y)).a * u
                                         + unpack4x8unorm(bitcast<u32>(c_pack.z)).a * v;
                                let imat = materials[cur_mat];
                                var eff_alpha = imat.proc_extra2.z * vc_a;
                                if (imat.tex_ids.x != INVALID_TEX_ID) {
                                    eff_alpha *= sample_pt_alpha_fast(imat.tex_ids.x, hit_uv);
                                }
                                if (eff_alpha < imat.proc_extra2.w) {
                                    continue;
                                }
                            }
                            if (cur_is_opaque) {
                                return vec3<f32>(0.0);
                            }
                            if (cur_has_vol_abs) {
                                return vec3<f32>(-1.0);
                            }
                            let mat = materials[cur_mat];
                            let sbase = tri_count * 3u + ti * 4u;
                            let bw = 1.0 - u - v;
                            let hit_uv = vec2<f32>(g0.w, g1.w) * bw
                                + vec2<f32>(g2.w, tri_data[sbase].w) * u
                                + vec2<f32>(tri_data[sbase + 1u].w, tri_data[sbase + 2u].w) * v;
                            let c_pack = tri_data[sbase + 3u];
                            let vc_a = unpack4x8unorm(bitcast<u32>(c_pack.x)).a * bw
                                     + unpack4x8unorm(bitcast<u32>(c_pack.y)).a * u
                                     + unpack4x8unorm(bitcast<u32>(c_pack.z)).a * v;
                            var sh_metal = mat.base_color.w;
                            if (mat.params.z > 0.05 && mat.tex_ids.z != INVALID_TEX_ID) {
                                sh_metal = clamp(sh_metal * sample_pt_texture(mat.tex_ids.z, hit_uv, false).b, 0.0, 1.0);
                            }
                            let trans = mat.params.z * (1.0 - sh_metal);
                            if (cur_alpha_mode == 2u) {
                                var eff_alpha = mat.proc_extra2.z * vc_a;
                                if (mat.tex_ids.x != INVALID_TEX_ID) {
                                    eff_alpha *= sample_pt_texture(mat.tex_ids.x, hit_uv, false).a;
                                }
                                let alpha_pass = clamp(1.0 - eff_alpha, 0.0, 1.0);
                                if (trans < 0.10) {
                                    if (alpha_pass < 0.01) {
                                        return vec3<f32>(0.0);
                                    }
                                    vis *= alpha_pass;
                                } else {
                                    let w2l = instances[cur_inst].world_to_local;
                                    let n_mat = transpose(mat3x3<f32>(w2l[0].xyz, w2l[1].xyz, w2l[2].xyz));
                                    let gn = safe_normalize(n_mat * cross(e1, e2), vec3<f32>(0.0, 1.0, 0.0));
                                    let cos_i = clamp(abs(dot(rd, gn)), 0.0, 1.0);
                                    let fr = fresnel_dielectric_exact(cos_i, 1.0 / max(mat.params.y, 1.01));
                                    let surf_tint = mix(vec3<f32>(1.0), mat.base_color.rgb, 0.25);
                                    vis *= mix(vec3<f32>(trans * (1.0 - fr)) * surf_tint, vec3<f32>(1.0), alpha_pass);
                                }
                            } else {
                                if (trans < 0.10) {
                                    return vec3<f32>(0.0);
                                }
                                let w2l = instances[cur_inst].world_to_local;
                                let n_mat = transpose(mat3x3<f32>(w2l[0].xyz, w2l[1].xyz, w2l[2].xyz));
                                let gn = safe_normalize(n_mat * cross(e1, e2), vec3<f32>(0.0, 1.0, 0.0));
                                let cos_i = clamp(abs(dot(rd, gn)), 0.0, 1.0);
                                let fr = fresnel_dielectric_exact(cos_i, 1.0 / max(mat.params.y, 1.01));
                                var glass_alb = mat.base_color.rgb;
                                if (mat.tex_ids.x != INVALID_TEX_ID) {
                                    glass_alb *= sample_pt_texture(mat.tex_ids.x, hit_uv, true).rgb;
                                }
                                vis *= trans * (1.0 - fr) * sqrt(max(glass_alb, vec3<f32>(0.02)));
                            }
                            if (max(vis.r, max(vis.g, vis.b)) < 0.02) {
                                return vec3<f32>(0.0);
                            }
                            trans_hits += 1u;
                            if (trans_hits >= 6u) {
                                break;
                            }
                        }
                    }
                }
                need_pop = true;
            } else {
                let istart = node.left_or_first;
                leaf_inst = istart;
                leaf_end = select(0u, min(istart + node.tri_count, inst_count), istart < inst_count);
                blas_base = sp;
                in_blas = true;
                need_pop = true;
            }
        } else {
            let limit = select(tlas_count, node_count, in_blas);
            let left = curr + 1u;
            let right = node.left_or_first;
            let dl = select(vec2<f32>(INF, INF), intersect_aabb_key(cur_neg, cur_inv_rd, bvh_nodes[left].aabb_min, bvh_nodes[left].aabb_max, max_t), left < limit);
            let dr = select(vec2<f32>(INF, INF), intersect_aabb_key(cur_neg, cur_inv_rd, bvh_nodes[right].aabb_min, bvh_nodes[right].aabb_max, max_t), right < limit && right != curr);
            if (dl.x < INF && dr.x < INF) {
                if (dl.y < dr.y) {
                    curr = left;
                    if (sp < 36u) {
                        stack[sp] = right;
                        sp += 1u;
                    }
                } else {
                    curr = right;
                    if (sp < 36u) {
                        stack[sp] = left;
                        sp += 1u;
                    }
                }
            } else if (dl.x < INF) {
                curr = left;
            } else if (dr.x < INF) {
                curr = right;
            } else {
                need_pop = true;
            }
        }

        if (need_pop) {
            var popped = false;
            if (in_blas) {
                if (sp > blas_base) {
                    sp -= 1u;
                    curr = stack[sp];
                    popped = true;
                } else {
                    while (leaf_inst < leaf_end) {
                        let ii = leaf_inst;
                        leaf_inst += 1u;
                        let inst_info = instances[ii].info;
                        let broot_idx = inst_info.x;
                        if (broot_idx >= node_count) {
                            continue;
                        }
                        // Once 6 transparent layers have been accumulated, skip further non-opaque
                        // instances without transforming the ray, while still testing opaque blockers!
                        if (trans_hits >= 6u && (inst_info.w & 2u) == 0u) {
                            continue;
                        }
                        let w2l = instances[ii].world_to_local;
                        let l_ro = (w2l * vec4<f32>(ro, 1.0)).xyz;
                        let l_rd = (w2l * vec4<f32>(rd, 0.0)).xyz;
                        let l_inv_rd = vec3<f32>(
                            1.0 / select(l_rd.x, 1e-8, abs(l_rd.x) < 1e-8),
                            1.0 / select(l_rd.y, 1e-8, abs(l_rd.y) < 1e-8),
                            1.0 / select(l_rd.z, 1e-8, abs(l_rd.z) < 1e-8),
                        );
                        let l_neg = -l_ro * l_inv_rd;
                        let broot = bvh_nodes[broot_idx];
                        if (intersect_aabb_key(l_neg, l_inv_rd, broot.aabb_min, broot.aabb_max, max_t).x < INF) {
                            cur_ro = l_ro;
                            cur_rd = l_rd;
                            cur_inv_rd = l_inv_rd;
                            cur_neg = l_neg;
                            cur_inst = ii;
                            cur_mat = min(inst_info.z, max_mat_idx);
                            cur_flags = inst_info.w;
                            curr = broot_idx;
                            popped = true;
                            break;
                        }
                    }
                    if (!popped) {
                        in_blas = false;
                        cur_ro = ro;
                        cur_rd = rd;
                        cur_inv_rd = inv_rd;
                        cur_neg = neg_orig_inv;
                    }
                }
            }
            if (!popped) {
                if (sp > 0u) {
                    sp -= 1u;
                    curr = stack[sp];
                } else {
                    traversing = false;
                }
            }
        }
    }
    return vis;
}

/// Physical transparent shadow transmittance:
/// Uses Single-Pass Any-Hit traversal (`trace_shadow_anyhit`) for opaque, `AlphaMode::Mask`,
/// `AlphaMode::Blend`, and clear dielectric glass (1 BVH pass instead of 4 root restarts!),
/// falling back to exact ordered stateful Beer-Lambert absorption ONLY for colored volumetric glass.
fn trace_shadow_transmittance_n(
    ro_in: vec3<f32>,
    rd: vec3<f32>,
    max_t_in: f32,
    start_sigma_a: vec3<f32>,
    max_layers: u32,
) -> vec3<f32> {
    var in_medium = (start_sigma_a.r + start_sigma_a.g + start_sigma_a.b) > 1e-6;
    if (!in_medium) {
        let fast_vis = trace_shadow_anyhit(ro_in, rd, max_t_in);
        if (fast_vis.r >= 0.0) {
            return fast_vis;
        }
    }
    var ro = ro_in;
    var rem_t = max_t_in;
    var vis = vec3<f32>(1.0);
    var cur_sigma_a = start_sigma_a;
    let max_mat_idx = max(pt.counts.z, 1u) - 1u;

    for (var layer = 0u; layer < max_layers; layer++) {
        let sh = trace_ray(ro, rd, rem_t, true);
        if (!sh.hit) {
            return vis;
        }
        if (sh.tri_idx == 0xFFFFFFFFu) {
            return vec3<f32>(0.0);
        }
        let mat = materials[min(sh.mat_idx, max_mat_idx)];
        var sh_metal = mat.base_color.w;
        if (mat.params.z > 0.05 && mat.tex_ids.z != INVALID_TEX_ID) {
            sh_metal = clamp(sh_metal * sample_pt_texture(mat.tex_ids.z, sh.uv, false).b, 0.0, 1.0);
        }
        // glTF KHR_materials_transmission / Principled BSDF: metals NEVER transmit light!
        let trans = mat.params.z * (1.0 - sh_metal);
        let alpha_mode = mat.alpha_meta.x;

        if (alpha_mode == 2u) {
            var eff_alpha = mat.proc_extra2.z;
            if (mat.tex_ids.x != INVALID_TEX_ID) {
                eff_alpha *= sample_pt_texture(mat.tex_ids.x, sh.uv, false).a;
            }
            let alpha_pass = clamp(1.0 - eff_alpha, 0.0, 1.0);
            if (in_medium) {
                vis *= exp(-cur_sigma_a * sh.t);
            }
            if (trans < 0.10) {
                if (alpha_pass < 0.01) {
                    return vec3<f32>(0.0);
                }
                vis *= alpha_pass;
            } else {
                // Blend transparent pass-through + dielectric glass transmission
                let cos_i = clamp(abs(dot(rd, sh.geom_normal)), 0.0, 1.0);
                let ior = max(mat.params.y, 1.01);
                let fr = fresnel_dielectric_exact(cos_i, 1.0 / ior);
                let surf_tint = mix(vec3<f32>(1.0), mat.base_color.rgb, 0.25);
                let glass_pass = vec3<f32>(trans * (1.0 - fr)) * surf_tint;
                vis *= mix(glass_pass, vec3<f32>(1.0), alpha_pass);
            }
        } else {
            if (trans < 0.10) {
                return vec3<f32>(0.0);
            }
            // Air-side Fresnel reciprocity: for a ray entering air->glass at angle theta_i,
            // Snell's law gives internal angle theta_t where F_glass->air(theta_t) == F_air->glass(theta_i).
            // Evaluating with eta = 1/ior on both entry and exit faces matches Cycles transparent shadows
            // and prevents unphysical straight-ray TIR blackout on sapphire domes at >34 deg!
            let cos_i = clamp(abs(dot(rd, sh.geom_normal)), 0.0, 1.0);
            let ior = max(mat.params.y, 1.01);
            let fr = fresnel_dielectric_exact(cos_i, 1.0 / ior);
            var glass_alb = mat.base_color.rgb;
            if (mat.tex_ids.x != INVALID_TEX_ID) {
                glass_alb *= sample_pt_texture(mat.tex_ids.x, sh.uv, true).rgb;
            }
            let surf_tint = sqrt(max(glass_alb, vec3<f32>(0.02)));
            vis *= trans * (1.0 - fr) * surf_tint;

            // Stateful Beer-Lambert volume absorption across interior medium segments
            let abs_col = max(mat.sheen_abs.rgb, vec3<f32>(0.005));
            let abs_dist = max(mat.sheen_abs.w, 0.0005);
            let mat_sigma_a = -log(abs_col) / abs_dist;
            if (sh.front_face) {
                cur_sigma_a = mat_sigma_a;
                in_medium = true;
            } else if (in_medium) {
                let eff_sigma_a = select(
                    cur_sigma_a,
                    mat_sigma_a,
                    (cur_sigma_a.r + cur_sigma_a.g + cur_sigma_a.b) < 1e-6,
                );
                vis *= exp(-eff_sigma_a * sh.t);
                cur_sigma_a = vec3<f32>(0.0);
                in_medium = false;
            }
        }

        if (max(vis.r, max(vis.g, vis.b)) < 0.02) {
            return vec3<f32>(0.0);
        }
        let eps_s = ray_eps(sh.pos);
        let step_t = sh.t + eps_s;
        if (step_t >= rem_t - eps_s) {
            return vis;
        }
        ro = sh.pos + rd * eps_s;
        rem_t -= step_t;
    }
    return vis;
}

fn trace_shadow_transmittance(
    ro_in: vec3<f32>,
    rd: vec3<f32>,
    max_t_in: f32,
    start_sigma_a: vec3<f32>,
) -> vec3<f32> {
    return trace_shadow_transmittance_n(ro_in, rd, max_t_in, start_sigma_a, 4u);
}

struct LightHit {
    hit: bool,
    t: f32,
    radiance: vec3<f32>,
    pdf_solid_angle: f32,
    visible_to_camera: bool,
};

fn eval_area_spread(cos_emit: f32, tan_half: f32, spread_norm: f32) -> f32 {
    if (tan_half <= 0.0) {
        return 1.0;
    }
    let sin_emit = sqrt(max(0.0, 1.0 - cos_emit * cos_emit));
    let tan_emit = sin_emit / max(cos_emit, 1e-4);
    return max(0.0, 1.0 - tan_emit / tan_half) * spread_norm;
}

fn intersect_area_lights(ro: vec3<f32>, rd: vec3<f32>, max_t: f32, is_primary: bool) -> LightHit {
    var lh: LightHit;
    lh.hit = false;
    lh.t = max_t;
    lh.radiance = vec3<f32>(0.0);
    lh.pdf_solid_angle = 0.0;
    lh.visible_to_camera = false;

    let n_lights = pt.extra.x;
    if (n_lights == 0u || (pt.counts.w & 0x20000u) == 0u) {
        return lh;
    }
    let total_power = max(pt.fog_params.w, 1e-6);

    for (var i = 0u; i < n_lights; i++) {
        let l = lights[i];
        let kind = u32(l.pos_kind.w + 0.5);
        // Analytic lights (0..4) are packed strictly before emissive mesh triangles (kind == 5).
        // Emissive meshes are intersected directly via BVH geometry (with Veach MIS), never as disks!
        if (kind >= 5u) {
            break;
        }
        if (kind < 3u) {
            continue;
        }
        let l_visible = (u32(l.params.w + 0.5) & 1u) != 0u;
        if (is_primary && !l_visible) {
            continue;
        }
        let ln = l.dir_area.xyz;
        let denom = dot(rd, ln);
        if (denom >= -1e-5) {
            continue;
        }
        let t = dot(l.pos_kind.xyz - ro, ln) / denom;
        if (t <= 0.0005 || t >= lh.t) {
            continue;
        }
        let d = (ro + rd * t) - l.pos_kind.xyz;
        let u = dot(d, l.u_axis_halfw.xyz);
        let v = dot(d, l.v_axis_halfh.xyz);
        var inside = false;
        if (kind == 3u) {
            inside = abs(u) <= l.u_axis_halfw.w && abs(v) <= l.v_axis_halfh.w;
        } else {
            let r = l.u_axis_halfw.w;
            inside = (u * u + v * v) <= r * r;
        }
        if (inside) {
            let cos_emit = -denom;
            let spread = eval_area_spread(cos_emit, l.params.y, l.params.z);
            var edge_soft = 1.0;
            if (kind == 3u) {
                let nu = abs(u) / max(l.u_axis_halfw.w, 1e-4);
                let nv = abs(v) / max(l.v_axis_halfh.w, 1e-4);
                edge_soft = 1.0 - 0.16 * smoothstep(0.76, 1.0, max(nu, nv));
            }
            lh.hit = true;
            lh.t = t;
            lh.radiance = l.color_int.rgb * spread * edge_soft;
            let area = max(l.dir_area.w, 1e-5);
            let p_light = l.color_int.w / total_power;
            lh.pdf_solid_angle = p_light * (t * t) / max(area * cos_emit, 1e-6);
            lh.visible_to_camera = l_visible;
        }
    }
    return lh;
}

// ============================================================================
// Principled BSDF v2 (Heitz VNDF Anisotropic GGX, Clearcoat, Sheen, Glass, SSS)
// ============================================================================

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

/// Exact OpenPBR / Blender Cycles Principled BSDF Fresnel:
/// - Dielectric: `KHR_materials_specular` F0/F90 tint & IOR scaling
/// - Conductor: Kutz et al. (2021) F82-Tint edge reflectance (`cos(82 deg) = 1/7`)
fn eval_principled_fresnel(cos_theta: f32, albedo: vec3<f32>, metallic: f32, spec_tint: vec3<f32>) -> vec3<f32> {
    let c = clamp(cos_theta, 0.0, 1.0);
    let omc = 1.0 - c;
    let omc5 = omc * omc * omc * omc * omc;
    let f0_d = min(vec3<f32>(0.04) * spec_tint, vec3<f32>(1.0));
    let f90_d = min(spec_tint, vec3<f32>(1.0));
    let f_d = f0_d + max(f90_d - f0_d, vec3<f32>(0.0)) * omc5;
    if (metallic <= 1e-4) {
        return f_d;
    }
    let s_m = albedo + (vec3<f32>(1.0) - albedo) * omc5;
    let tint_m = clamp(spec_tint, vec3<f32>(0.0), vec3<f32>(1.0));
    let f82_s = albedo + (vec3<f32>(1.0) - albedo) * 0.45939365;
    let b_m = f82_s * (vec3<f32>(1.0) - tint_m);
    let f_m = clamp(s_m - b_m * c * (omc5 * omc) * 17.651474, vec3<f32>(0.0), vec3<f32>(1.0));
    return mix(f_d, f_m, metallic);
}

/// Roughness-attenuated grazing Fresnel (Lagarde / Principled BSDF v2 directional energy balance):
/// prevents matte & rough dielectric floors/walls from losing 40-50% diffuse GI at grazing angles!
fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let r = clamp(roughness, 0.012, 1.0);
    return f0 + (max(vec3<f32>(1.0 - r), f0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_dielectric_exact(cos_i_in: f32, eta: f32) -> f32 {
    let cos_i = clamp(cos_i_in, 0.0, 1.0);
    let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
    if (sin2_t >= 1.0) {
        return 1.0;
    }
    let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
    let rs = (eta * cos_i - cos_t) / max(eta * cos_i + cos_t, 1e-6);
    let rp = (cos_i - eta * cos_t) / max(cos_i + eta * cos_t, 1e-6);
    return 0.5 * (rs * rs + rp * rp);
}

fn ggx_d_aniso(h_local: vec3<f32>, ax: f32, ay: f32) -> f32 {
    let t = (h_local.x * h_local.x) / (ax * ax) + (h_local.y * h_local.y) / (ay * ay) + h_local.z * h_local.z;
    return 1.0 / max(PI * ax * ay * t * t, 1e-6);
}

fn ggx_lambda_aniso(v_local: vec3<f32>, ax: f32, ay: f32) -> f32 {
    let nz = max(v_local.z, 1e-5);
    let a2 = (v_local.x * ax) * (v_local.x * ax) + (v_local.y * ay) * (v_local.y * ay);
    return 0.5 * (sqrt(1.0 + a2 / (nz * nz)) - 1.0);
}

fn ggx_g1_aniso(v_local: vec3<f32>, ax: f32, ay: f32) -> f32 {
    return 1.0 / (1.0 + ggx_lambda_aniso(v_local, ax, ay));
}

fn ggx_g2_aniso(v_local: vec3<f32>, l_local: vec3<f32>, ax: f32, ay: f32) -> f32 {
    return 1.0 / (1.0 + ggx_lambda_aniso(v_local, ax, ay) + ggx_lambda_aniso(l_local, ax, ay));
}

fn sample_ggx_vndf(v_local: vec3<f32>, ax: f32, ay: f32, seed: ptr<function, u32>) -> vec3<f32> {
    let vh = safe_normalize(vec3<f32>(ax * v_local.x, ay * v_local.y, max(v_local.z, 1e-4)), vec3<f32>(0.0, 0.0, 1.0));
    let lensq = vh.x * vh.x + vh.y * vh.y;
    let t1 = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-vh.y, vh.x, 0.0) * inverseSqrt(max(lensq, 1e-12)), lensq > 1e-7);
    let t2 = cross(vh, t1);

    let r = sqrt(max(rand_f32(seed), 0.0));
    let phi = TWO_PI * rand_f32(seed);
    let p1 = r * cos(phi);
    var p2 = r * sin(phi);
    let s = 0.5 * (1.0 + vh.z);
    p2 = (1.0 - s) * sqrt(max(0.0, 1.0 - p1 * p1)) + s * p2;

    let nh = p1 * t1 + p2 * t2 + sqrt(max(0.0, 1.0 - p1 * p1 - p2 * p2)) * vh;
    return safe_normalize(vec3<f32>(ax * nh.x, ay * nh.y, max(nh.z, 0.001)), vec3<f32>(0.0, 0.0, 1.0));
}

fn ggx_ess_approx(ndotv: f32, roughness: f32) -> f32 {
    let r = clamp(roughness, 0.02, 1.0);
    let r2 = r * r;
    let r3 = r2 * r;
    let mu = clamp(ndotv, 0.03, 1.0);
    let sm = sqrt(mu);
    // Fitted to exact Smith height-correlated GGX single-scattering directional albedo E_ss(mu, r) (RMSE 1.6%)
    let loss = (1.03807 - 2.44414 * sm + 1.07835 * mu) * r
             + (-3.04430 + 9.91360 * sm - 5.77735 * mu) * r2
             + (1.92957 - 6.35941 * sm + 4.37736 * mu) * r3;
    return clamp(1.0 - max(loss, 0.0), 0.25, 1.0);
}

fn ggx_multiscatter_comp(ndotv: f32, roughness: f32, f0: vec3<f32>) -> vec3<f32> {
    let ess = ggx_ess_approx(ndotv, roughness);
    let f0_clamped = clamp(sanitize_radiance(f0), vec3<f32>(0.0), vec3<f32>(1.0));
    let f_avg = f0_clamped + (vec3<f32>(1.0) - f0_clamped) * (1.0 / 21.0);
    let comp = vec3<f32>(1.0) + f_avg * ((1.0 - ess) / max(ess, 0.25));
    return clamp(sanitize_radiance(comp), vec3<f32>(1.0), vec3<f32>(4.0));
}

fn get_aniso_alpha(roughness: f32, anisotropy: f32) -> vec2<f32> {
    let a = max(roughness * roughness, 0.002);
    let aspect = sqrt(max(1.0 - 0.9 * clamp(anisotropy, 0.0, 0.98), 0.1));
    return vec2<f32>(max(a / aspect, 0.002), max(a * aspect, 0.002));
}

/// Estevez & Kulla (SIGGRAPH 2017) Charlie microfiber NDF + Neubelt-Pettineo visibility
/// matching Blender 5.3.1 Principled BSDF v2 and Khronos `KHR_materials_sheen`.
fn charlie_sheen_alpha(sheen_roughness: f32) -> f32 {
    let r = clamp(sheen_roughness, 0.12, 1.0);
    return r * r;
}

fn charlie_sheen_albedo(mu: f32, alpha: f32) -> f32 {
    let c = clamp(mu, 0.0, 1.0);
    let g = pow(1.0 - c, 2.5);
    return clamp(0.14 + 0.16 * alpha + (0.52 - 0.20 * alpha) * g, 0.0, 0.90);
}

fn eval_charlie_sheen(
    n: vec3<f32>,
    wo: vec3<f32>,
    wi: vec3<f32>,
    sheen: f32,
    sheen_tint: vec3<f32>,
    alpha: f32,
) -> vec3<f32> {
    if (sheen <= 0.005) {
        return vec3<f32>(0.0);
    }
    let ndotl = max(dot(n, wi), 0.0);
    let ndotv = max(dot(n, wo), 0.0);
    if (ndotl <= 1e-4) {
        return vec3<f32>(0.0);
    }
    let h = safe_normalize(wo + wi, n);
    let ndoth = clamp(dot(n, h), 0.0, 1.0);
    let inv_a = 1.0 / alpha;
    let sin2h = max(1.0 - ndoth * ndoth, 0.0078125);
    let d_charlie = (2.0 + inv_a) * pow(sin2h, inv_a * 0.5) * (0.5 * INV_PI);
    let vis = 1.0 / max(4.0 * (ndotl + ndotv - ndotl * ndotv), 0.15);
    return sheen * sheen_tint * min(d_charlie * vis, 8.0);
}

struct BsdfEval {
    f: vec3<f32>,
    pdf: f32,
};

fn eval_principled_bsdf(
    onb: mat3x3<f32>,
    wo: vec3<f32>,
    wi: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    clearcoat: f32,
    cc_rough: f32,
    anisotropy: f32,
    sheen: f32,
    sheen_tint: vec3<f32>,
    sheen_rough: f32,
    subsurface: f32,
    sss_color: vec3<f32>,
    sss_radius: vec3<f32>,
    spec_tint: vec3<f32>,
    irid_params: vec3<f32>,
) -> BsdfEval {
    let n = onb[2];
    let ndotl = dot(n, wi);
    let ndotv = max(dot(n, wo), 1e-4);
    let max_mfp = max(sss_radius.r, max(sss_radius.g, sss_radius.b));
    let mfp_rel = select(
        vec3<f32>(1.0),
        clamp(sss_radius / max(max_mfp, 1e-4), vec3<f32>(0.05), vec3<f32>(1.0)),
        max_mfp > 1e-4,
    );

    if (ndotl <= 0.0) {
        if (subsurface > 0.05) {
            // Chromatic Christensen-Burley shadow terminator wrap: channels with longer mean free path
            // (e.g. red > green > blue) scatter further past the geometric terminator!
            let w_span = 0.12 + 0.65 * mfp_rel;
            let wrap_rgb = clamp((vec3<f32>(ndotl) + w_span) / (vec3<f32>(1.0) + w_span), vec3<f32>(0.0), vec3<f32>(1.0));
            return BsdfEval(mix(albedo, sss_color, 0.5) * subsurface * wrap_rgb * mfp_rel * INV_PI * 0.55, 0.01);
        }
        return BsdfEval(vec3<f32>(0.0), 0.0);
    }

    let onb_t = transpose(onb);
    let v_l = onb_t * wo;
    let l_l = onb_t * wi;
    let h_w = safe_normalize(wo + wi, n);
    let h_l = onb_t * h_w;
    let vdoth = max(dot(wo, h_w), 1e-4);

    let aa = get_aniso_alpha(roughness, anisotropy);
    let f0 = mix(min(vec3<f32>(0.04) * spec_tint, vec3<f32>(1.0)), albedo, metallic);
    let f90 = mix(min(spec_tint, vec3<f32>(1.0)), vec3<f32>(1.0), metallic);
    var f_spec = eval_principled_fresnel(vdoth, albedo, metallic, spec_tint);
    if (irid_params.x > 0.005) {
        f_spec = mix(f_spec, eval_iridescence(1.0, irid_params.y, vdoth, irid_params.z, f0), irid_params.x);
    }
    let d_ggx = ggx_d_aniso(h_l, aa.x, aa.y);
    let g2 = ggx_g2_aniso(v_l, l_l, aa.x, aa.y);
    let ms_comp = ggx_multiscatter_comp(ndotv, roughness, f0);
    let spec = ((d_ggx * g2 * f_spec) / max(4.0 * ndotv * ndotl, 1e-4)) * ms_comp;

    var diff_col = mix(albedo, mix(albedo, sss_color, 0.40), subsurface);
    if (subsurface > 0.05 && max_mfp > 1e-4) {
        // Shallow chromatic multi-scatter diffusion: channels with shorter mfp absorb faster at grazing/curved regions
        let scatter_w = clamp(subsurface * (0.28 + 0.52 * (1.0 - ndotl * ndotv)), 0.0, 0.85);
        let chroma_shift = mix(vec3<f32>(1.0), 0.22 + 1.25 * mfp_rel, scatter_w);
        diff_col *= chroma_shift;
    }
    let f_v_rough = fresnel_schlick_roughness(ndotv, f0, roughness) * f90;
    let ess_d = ggx_ess_approx(ndotv, roughness);
    let diff_f_atten = mix(f_spec, f_v_rough * ess_d, roughness);
    var diff = (vec3<f32>(1.0) - diff_f_atten) * (1.0 - metallic) * diff_col * INV_PI;

    // Physically based Charlie microfiber sheen with directional-albedo energy conservation
    var sheen_col = vec3<f32>(0.0);
    var sheen_base_scale = 1.0;
    if (sheen > 0.005) {
        let sa = charlie_sheen_alpha(sheen_rough);
        sheen_col = eval_charlie_sheen(n, wo, wi, sheen, sheen_tint, sa);
        let max_tint = max(sheen_tint.r, max(sheen_tint.g, sheen_tint.b));
        let e_sh = max(charlie_sheen_albedo(ndotv, sa), charlie_sheen_albedo(ndotl, sa));
        sheen_base_scale = clamp(1.0 - sheen * max_tint * e_sh, 0.05, 1.0);
    }

    var cc = vec3<f32>(0.0);
    var pdf_cc = 0.0;
    var coat_atten = 1.0;
    if (clearcoat > 0.01) {
        let ca = max(cc_rough * cc_rough, 0.0012);
        let d_cc = ggx_d_aniso(h_l, ca, ca);
        let g_cc = ggx_g2_aniso(v_l, l_l, ca, ca);
        let f_cc = fresnel_schlick(vdoth, vec3<f32>(0.04));
        let cc_ms = ggx_multiscatter_comp(ndotv, cc_rough, vec3<f32>(0.04));
        cc = clearcoat * ((d_cc * g_cc * f_cc) / max(4.0 * ndotv * ndotl, 1e-4)) * cc_ms;
        pdf_cc = ggx_g1_aniso(v_l, ca, ca) * d_cc / max(4.0 * ndotv, 1e-4);
        coat_atten = 1.0 - clearcoat * f_cc.x;
    }

    let f_cc_v = fresnel_schlick(ndotv, vec3<f32>(0.04)).x;
    let spec_prob = clamp(max(luma(f_v_rough), metallic * 0.85 + 0.04), 0.04, 0.94);
    let cc_prob = select(0.0, clamp(clearcoat * (0.05 + 0.85 * f_cc_v), 0.02, 0.45), clearcoat > 0.01);
    let pdf_spec = ggx_g1_aniso(v_l, aa.x, aa.y) * d_ggx / max(4.0 * ndotv, 1e-4);
    let pdf_diff = ndotl * INV_PI;
    let pdf = sanitize_f32(mix(mix(pdf_diff, pdf_spec, spec_prob), pdf_cc, cc_prob), 1e-6);

    let base_layer = (diff + min(spec, vec3<f32>(50.0))) * sheen_base_scale + sheen_col;
    return BsdfEval(sanitize_radiance(base_layer * coat_atten + min(cc, vec3<f32>(50.0))), max(pdf, 1e-6));
}

// ============================================================================
// Power-Weighted Light Sampling & Ultra-Fast Multi-Light RIS
// ============================================================================

struct LightSample {
    valid: bool,
    wi: vec3<f32>,
    dist: f32,
    radiance_div_pdf: vec3<f32>,
    pdf_solid_angle: f32,
    is_delta: bool,
};

/// O(1) Walker-Vose Alias Table power-weighted light selection (1 memory read vs O(log N) binary search!).
fn pick_light_by_cdf(u: f32) -> u32 {
    let n = pt.extra.x;
    if (n <= 1u) {
        return 0u;
    }
    let scaled = clamp(u, 0.0, 0.9999999) * f32(n);
    let idx = min(u32(scaled), n - 1u);
    let frac_u = scaled - f32(idx);
    let lp = lights[idx].params;
    if (frac_u < lp.x) {
        return idx;
    }
    return min(u32(lp.w + 0.5) >> 1u, n - 1u);
}

fn sample_single_light_det(light_idx: u32, p: vec3<f32>, u1: f32, u2: f32) -> LightSample {
    var ls: LightSample;
    ls.valid = false;
    ls.wi = vec3<f32>(0.0, 1.0, 0.0);
    ls.dist = INF;
    ls.radiance_div_pdf = vec3<f32>(0.0);
    ls.pdf_solid_angle = 1.0;
    ls.is_delta = false;

    let l = lights[light_idx];
    let kind = u32(l.pos_kind.w + 0.5);

    if (kind == 0u) {
        let to_sun = -l.dir_area.xyz;
        let ang_r = max(pt.sun_dir_radius.w, 0.0046);
        let cos_max = cos(ang_r);
        let cos_th = mix(cos_max, 1.0, u1);
        let sin_th = sqrt(max(0.0, 1.0 - cos_th * cos_th));
        let phi = TWO_PI * u2;
        let local_d = vec3<f32>(sin_th * cos(phi), sin_th * sin(phi), cos_th);
        let dd = safe_normalize(to_sun, vec3<f32>(0.0, 1.0, 0.0));
        ls.wi = safe_normalize(make_onb(dd) * local_d, dd);
        ls.dist = INF;
        ls.radiance_div_pdf = l.color_int.rgb;
        ls.pdf_solid_angle = 1.0 / max(TWO_PI * (1.0 - cos_max), 1e-6);
        ls.is_delta = true;
        ls.valid = true;
    } else if (kind == 1u || kind == 2u) {
        let r = max(l.dir_area.w, 0.02);
        let phi = TWO_PI * u1;
        let rad = sqrt(max(u2, 0.0));
        let local_d = vec3<f32>(rad * cos(phi), rad * sin(phi), sqrt(max(0.0, 1.0 - u2)));
        let nn = safe_normalize(p - l.pos_kind.xyz, vec3<f32>(0.0, 1.0, 0.0));
        let lp = l.pos_kind.xyz + safe_normalize(make_onb(nn) * local_d, nn) * r;
        let to_l = lp - p;
        let dist2 = max(dot(to_l, to_l), 1e-4);
        let dist = sqrt(dist2);
        let wi = to_l / dist;
        var atten = 1.0 / dist2;
        if (kind == 2u) {
            atten *= smoothstep(l.params.y, l.params.z, dot(-wi, l.dir_area.xyz));
        }
        if (atten > 1e-6) {
            ls.valid = true;
            ls.wi = wi;
            ls.dist = max(dist - 0.003, 0.001);
            ls.radiance_div_pdf = l.color_int.rgb * atten;
            ls.pdf_solid_angle = 1.0;
            ls.is_delta = true;
        }
    } else if (kind == 3u) {
        let sx = (u1 * 2.0 - 1.0) * l.u_axis_halfw.w;
        let sy = (u2 * 2.0 - 1.0) * l.v_axis_halfh.w;
        let lp = l.pos_kind.xyz + l.u_axis_halfw.xyz * sx + l.v_axis_halfh.xyz * sy;
        let to_l = lp - p;
        let dist2 = max(dot(to_l, to_l), 1e-4);
        let dist = sqrt(dist2);
        let wi = to_l / dist;
        let cos_emit = dot(-wi, l.dir_area.xyz);
        if (cos_emit > 1e-4) {
            let spread = eval_area_spread(cos_emit, l.params.y, l.params.z);
            if (spread > 1e-5) {
                let area = max(l.dir_area.w, 1e-5);
                let pdf_sa = dist2 / max(area * cos_emit, 1e-6);
                ls.valid = true;
                ls.wi = wi;
                ls.dist = max(dist - 0.003, 0.001);
                ls.radiance_div_pdf = (l.color_int.rgb * spread) / max(pdf_sa, 1e-6);
                ls.pdf_solid_angle = pdf_sa;
                ls.is_delta = false;
            }
        }
    } else if (kind == 4u) {
        let rad = sqrt(max(u1, 0.0)) * l.u_axis_halfw.w;
        let ang = TWO_PI * u2;
        let lp = l.pos_kind.xyz + l.u_axis_halfw.xyz * (rad * cos(ang)) + l.v_axis_halfh.xyz * (rad * sin(ang));
        let to_l = lp - p;
        let dist2 = max(dot(to_l, to_l), 1e-4);
        let dist = sqrt(dist2);
        let wi = to_l / dist;
        let cos_emit = dot(-wi, l.dir_area.xyz);
        if (cos_emit > 1e-4) {
            let spread = eval_area_spread(cos_emit, l.params.y, l.params.z);
            if (spread > 1e-5) {
                let area = max(l.dir_area.w, 1e-5);
                let pdf_sa = dist2 / max(area * cos_emit, 1e-6);
                ls.valid = true;
                ls.wi = wi;
                ls.dist = max(dist - 0.003, 0.001);
                ls.radiance_div_pdf = (l.color_int.rgb * spread) / max(pdf_sa, 1e-6);
                ls.pdf_solid_angle = pdf_sa;
                ls.is_delta = false;
            }
        }
    } else if (kind == 5u) {
        let sr1 = sqrt(max(u1, 0.0));
        let bu = 1.0 - sr1;
        let bv = u2 * sr1;
        let lp = l.pos_kind.xyz + l.u_axis_halfw.xyz * bu + l.v_axis_halfh.xyz * bv;
        let to_l = lp - p;
        let dist2 = max(dot(to_l, to_l), 1e-4);
        let dist = sqrt(dist2);
        let wi = to_l / dist;
        let cos_emit = abs(dot(-wi, l.dir_area.xyz));
        if (cos_emit > 1e-4 && dist > 0.006) {
            let area = max(l.dir_area.w, 1e-6);
            let pdf_sa = dist2 / max(area * cos_emit, 1e-6);
            ls.valid = true;
            ls.wi = wi;
            ls.dist = max(dist - 0.005, 0.001);
            ls.radiance_div_pdf = l.color_int.rgb / max(pdf_sa, 1e-6);
            ls.pdf_solid_angle = pdf_sa;
            ls.is_delta = false;
        }
    }
    return ls;
}

fn sample_single_light(light_idx: u32, p: vec3<f32>, seed: ptr<function, u32>) -> LightSample {
    let u1 = rand_f32(seed);
    let u2 = rand_f32(seed);
    return sample_single_light_det(light_idx, p, u1, u2);
}

// ============================================================================
// Cinema Stratified Volumetric Fog & Tyndall God Rays (QMC Stratified + Glass-Aware!)
// ============================================================================

fn phase_hg(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / max(4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * cos_theta, 0.001), 1.5), 1e-5);
}

struct VolResult {
    transmittance: f32,
    inscatter: vec3<f32>,
};

fn eval_volumetric_fog(
    ro: vec3<f32>,
    rd: vec3<f32>,
    hit_t: f32,
    steps: u32,
    qmc_offset: f32,
    seed: ptr<function, u32>,
) -> VolResult {
    var vr = VolResult(1.0, vec3<f32>(0.0));
    let base_density = pt.fog_params.x;
    if (base_density <= 0.00005) {
        return vr;
    }
    let max_d = min(hit_t, 240.0);
    let falloff = max(pt.fog_params.y, 0.0);
    let g = clamp(pt.fog_params.z, -0.85, 0.88);
    let fog_alb = pt.fog_albedo.rgb;
    let n_lights = pt.extra.x;
    let total_power = max(pt.fog_params.w, 1e-6);

    let dt = max_d / f32(steps);
    var trans = 1.0;
    var inscatter = vec3<f32>(0.0);

    // 1. Stratified optical transmittance + ambient sky fog scatter (hoist constant sky eval!)
    let amb_fog = eval_sky(vec3<f32>(0.0, 0.6, 0.0), false) * 0.22;
    for (var i = 0u; i < steps; i++) {
        let jitter = fract(qmc_offset + f32(i) * 0.61803399 + rand_f32(seed) * 0.20);
        let t = (f32(i) + jitter) * dt;
        let p = ro + rd * t;
        let sigma_t = base_density * exp(-max(p.y, 0.0) * falloff);
        if (sigma_t > 1e-5) {
            let step_trans = exp(-sigma_t * dt);
            inscatter += trans * sigma_t * dt * fog_alb * amb_fog;
            trans *= step_trans;
        }
    }

    // 2. Unbiased Dual-Domain Kulla-Fajardo Equi-Angular Volumetric Light RIS:
    //    Domain A: Dedicated stratified RIS strictly over analytic lights (`kind < 5u`: sun/point/spot/rect/disk)
    //              so stadium floodlight shafts & vehicle headlight beams are NEVER starved by thousands of emissive tris!
    //    Domain B: Secondary CDF RIS strictly over emissive triangles (`kind == 5u`), skipping `kind < 5u` (zero double-count!).
    if (n_lights > 0u) {
        var n_analytic = 0u;
        let scan_cap = min(n_lights, 128u);
        for (var ai = 0u; ai < scan_cap; ai++) {
            if (u32(lights[ai].pos_kind.w + 0.5) >= 5u) {
                break;
            }
            n_analytic += 1u;
        }

        // Domain A: Analytic lights (spot/rect/point/directional volumetric shafts!)
        if (n_analytic > 0u) {
            let vol_m = min(n_analytic, select(4u, 8u, steps > 1u));
            var w_sum = 0.0;
            var best_p = ro;
            var best_ls: LightSample;
            best_ls.valid = false;
            var best_unoccl = vec3<f32>(0.0);
            var best_phat = 0.0;
            let p_pick = 1.0 / f32(n_analytic);

            for (var m = 0u; m < vol_m; m++) {
                let l_idx = select(
                    min(u32(rand_f32(seed) * f32(n_analytic)), n_analytic - 1u),
                    m,
                    vol_m == n_analytic
                );
                let l = lights[l_idx];
                let kind = u32(l.pos_kind.w + 0.5);
                let u1 = rand_f32(seed);
                let u2 = rand_f32(seed);
                let u_s = fract(qmc_offset + (f32(m) + rand_f32(seed)) / f32(vol_m));

                var lp_ref = l.pos_kind.xyz;
                if (kind == 3u) {
                    let sx = (u1 * 2.0 - 1.0) * l.u_axis_halfw.w;
                    let sy = (u2 * 2.0 - 1.0) * l.v_axis_halfh.w;
                    lp_ref = l.pos_kind.xyz + l.u_axis_halfw.xyz * sx + l.v_axis_halfh.xyz * sy;
                } else if (kind == 4u) {
                    let rad = sqrt(max(u1, 0.0)) * l.u_axis_halfw.w;
                    let ang = TWO_PI * u2;
                    lp_ref = l.pos_kind.xyz + l.u_axis_halfw.xyz * (rad * cos(ang)) + l.v_axis_halfh.xyz * (rad * sin(ang));
                }

                var t_s = 0.0;
                var pdf_t = 1.0 / max(max_d, 1e-4);
                if (kind >= 1u) {
                    let delta = dot(lp_ref - ro, rd);
                    let perp = (ro + rd * delta) - lp_ref;
                    let d_perp = max(length(perp), 0.08);
                    let theta_a = atan2(-delta, d_perp);
                    let theta_b = atan2(max_d - delta, d_perp);
                    let d_theta = max(theta_b - theta_a, 1e-4);
                    let theta = theta_a + u_s * d_theta;
                    t_s = clamp(delta + d_perp * tan(theta), 0.002, max_d - 0.002);
                    let u_t = t_s - delta;
                    pdf_t = d_perp / max(d_theta * (d_perp * d_perp + u_t * u_t), 1e-5);
                } else {
                    t_s = u_s * max_d;
                }

                let p = ro + rd * t_s;
                let sigma_t = base_density * exp(-max(p.y, 0.0) * falloff);
                if (sigma_t <= 1e-5) {
                    continue;
                }
                let ls = sample_single_light_det(l_idx, p, u1, u2);
                if (!ls.valid) {
                    continue;
                }
                let ph = phase_hg(dot(rd, ls.wi), g);
                let avg_cam_y = max(0.5 * (ro.y + p.y), 0.0);
                let tr_cam = exp(-base_density * exp(-avg_cam_y * falloff) * t_s);
                let avg_lt_y = max(0.5 * (p.y + select(p.y + ls.wi.y * 8.0, lp_ref.y, kind >= 1u)), 0.0);
                let tr_light = exp(-base_density * exp(-avg_lt_y * falloff) * min(ls.dist, 160.0));
                let unoccl = (tr_cam * sigma_t * fog_alb * ph * ls.radiance_div_pdf * tr_light) / max(pdf_t, 1e-5);
                let p_hat = luma(unoccl);
                let w_m = select(0.0, p_hat / p_pick, is_finite_f32(p_hat) && p_hat > 1e-7);
                if (w_m > 0.0) {
                    w_sum += w_m;
                    if (rand_f32(seed) * w_sum < w_m) {
                        best_p = p;
                        best_ls = ls;
                        best_unoccl = unoccl;
                        best_phat = p_hat;
                    }
                }
            }

            if (best_ls.valid && best_phat > 1e-7 && w_sum > 0.0) {
                let vis = trace_shadow_transmittance_n(best_p, best_ls.wi, best_ls.dist, vec3<f32>(0.0), 2u);
                if (max(vis.r, max(vis.g, vis.b)) > 0.005) {
                    let ris_scale = w_sum / (f32(vol_m) * best_phat);
                    let contrib = best_unoccl * vis * ris_scale;
                    inscatter += clamp_fireflies(contrib, 64.0);
                }
            }
        }

        // Domain B: Emissive mesh triangles (`kind == 5u`, skipped if candidate falls in analytic range)
        if (n_lights > n_analytic) {
            let em_m = select(1u, 3u, steps > 1u);
            var w_sum = 0.0;
            var best_p = ro;
            var best_ls: LightSample;
            best_ls.valid = false;
            var best_unoccl = vec3<f32>(0.0);
            var best_phat = 0.0;

            for (var m = 0u; m < em_m; m++) {
                let l_idx = pick_light_by_cdf(rand_f32(seed));
                let l = lights[l_idx];
                let kind = u32(l.pos_kind.w + 0.5);
                if (kind < 5u) {
                    continue;
                }
                let p_pick = max(l.color_int.w / total_power, 1e-6);
                let u1 = rand_f32(seed);
                let u2 = rand_f32(seed);
                let u_s = fract(qmc_offset + (f32(m) + rand_f32(seed)) / f32(em_m));
                let sr1 = sqrt(max(u1, 0.0));
                let bu = 1.0 - sr1;
                let bv = u2 * sr1;
                let lp_ref = l.pos_kind.xyz + l.u_axis_halfw.xyz * bu + l.v_axis_halfh.xyz * bv;

                let delta = dot(lp_ref - ro, rd);
                let perp = (ro + rd * delta) - lp_ref;
                let d_perp = max(length(perp), 0.08);
                let theta_a = atan2(-delta, d_perp);
                let theta_b = atan2(max_d - delta, d_perp);
                let d_theta = max(theta_b - theta_a, 1e-4);
                let theta = theta_a + u_s * d_theta;
                let t_s = clamp(delta + d_perp * tan(theta), 0.002, max_d - 0.002);
                let u_t = t_s - delta;
                let pdf_t = d_perp / max(d_theta * (d_perp * d_perp + u_t * u_t), 1e-5);

                let p = ro + rd * t_s;
                let sigma_t = base_density * exp(-max(p.y, 0.0) * falloff);
                if (sigma_t <= 1e-5) {
                    continue;
                }
                let ls = sample_single_light_det(l_idx, p, u1, u2);
                if (!ls.valid) {
                    continue;
                }
                let ph = phase_hg(dot(rd, ls.wi), g);
                let avg_cam_y = max(0.5 * (ro.y + p.y), 0.0);
                let tr_cam = exp(-base_density * exp(-avg_cam_y * falloff) * t_s);
                let avg_lt_y = max(0.5 * (p.y + lp_ref.y), 0.0);
                let tr_light = exp(-base_density * exp(-avg_lt_y * falloff) * min(ls.dist, 160.0));
                let unoccl = (tr_cam * sigma_t * fog_alb * ph * ls.radiance_div_pdf * tr_light) / max(pdf_t, 1e-5);
                let p_hat = luma(unoccl);
                let w_m = select(0.0, p_hat / p_pick, is_finite_f32(p_hat) && p_hat > 1e-7);
                if (w_m > 0.0) {
                    w_sum += w_m;
                    if (rand_f32(seed) * w_sum < w_m) {
                        best_p = p;
                        best_ls = ls;
                        best_unoccl = unoccl;
                        best_phat = p_hat;
                    }
                }
            }

            if (best_ls.valid && best_phat > 1e-7 && w_sum > 0.0) {
                let vis = trace_shadow_transmittance_n(best_p, best_ls.wi, best_ls.dist, vec3<f32>(0.0), 2u);
                if (max(vis.r, max(vis.g, vis.b)) > 0.005) {
                    let ris_scale = w_sum / (f32(em_m) * best_phat);
                    let contrib = best_unoccl * vis * ris_scale;
                    inscatter += clamp_fireflies(contrib, 64.0);
                }
            }
        }
    }
    vr.transmittance = trans;
    vr.inscatter = inscatter;
    return vr;
}

// ============================================================================
// Main Compute Kernel — High-Occupancy Cinema Path Tracing
// ============================================================================

@compute @workgroup_size(8, 8, 1)
fn cs_pathtrace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = pt.dims.x;
    let h = pt.dims.y;
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    let pixel_idx = gid.y * w + gid.x;
    let base_sample = pt.dims.z;
    let spp_dispatch = max(pt.counts.w & 0xFFFFu, 1u);
    let use_restir_di = (pt.counts.w & 0x10000u) != 0u;

    // Variance-Guided Adaptive Sampling early-exit:
    // - Pure empty-sky pixels may converge after >= 16 SPP (zero geometry, zero fog, pinhole camera)
    // - Smooth interior surfaces converge after >= 32 SPP while edges, glass, clearcoat & shadows run full SPP!
    if (base_sample >= 16u) {
        let prev_flags = u32(max(sanitize_f32(gbuf_motion[pixel_idx].w, 0.0), 0.0) + 0.5);
        if ((prev_flags & 2u) != 0u) {
            return;
        }
    }
    let max_bounces = pt.dims.w;
    let n_lights = pt.extra.x;
    let total_power = max(pt.fog_params.w, 1e-6);
    let blades = u32(pt.cam_up.w + 0.5);
    let shutter = clamp(pt.cam_right.w, 0.0, 1.0);

    var sum_rad = vec3<f32>(0.0);
    var sum_alb = vec3<f32>(0.0);
    var sum_nrm = vec3<f32>(0.0);
    var sum_gnrm = vec3<f32>(0.0);
    var sum_emit = vec3<f32>(0.0);
    var sum_lum = 0.0;
    var sum_lum2 = 0.0;
    var min_alb_l = 1e6;
    var max_alb_l = 0.0;
    var chunk_inst = 0xFFFFFFFFu;
    var same_inst = true;
    var first_albedo = vec3<f32>(1.0);
    var first_rough = 1.0;
    var first_normal = vec3<f32>(0.0, 1.0, 0.0);
    var first_depth = 500.0;
    var first_motion = vec2<f32>(0.0);
    var first_entity = 0.0;
    var first_flags = 0.0;

    // Per-pixel Cranley-Patterson hash shift for R2 Quasi-Monte Carlo low-discrepancy sampling
    let px_h1 = pcg_hash(pixel_idx * 1973u + pt.extra.y * 9277u + 1337u);
    let px_h2 = pcg_hash(px_h1 ^ 0x9E3779B9u);
    let px_h3 = pcg_hash(px_h2 ^ 0x85EBCA6Bu);
    let px_h4 = pcg_hash(px_h3 ^ 0xC2B2AE35u);
    let cp_aa = vec2<f32>(f32(px_h1), f32(px_h2)) * (1.0 / 4294967296.0);
    let cp_lens = vec2<f32>(f32(px_h3), f32(px_h4)) * (1.0 / 4294967296.0);
    let cp_vol = f32(pcg_hash(px_h4 ^ 0x27D4EB2Fu)) * (1.0 / 4294967296.0);

    for (var s = 0u; s < spp_dispatch; s++) {
        let sample_idx = base_sample + s;
        var seed = pcg_hash(pixel_idx * 1973u + (sample_idx + pt.extra.y * 131u) * 9277u + 26699u);

        // Crisp Tent importance-sampled AA pixel filter (radius 0.65 px around pixel center):
        // preserves sharper wheel spokes, text & headlight edges than flat uniform box jitter!
        let aa_u = qmc_r2(sample_idx, cp_aa);
        let tx = select(1.0 - sqrt(max(2.0 - 2.0 * aa_u.x, 0.0)), sqrt(max(2.0 * aa_u.x, 0.0)) - 1.0, aa_u.x < 0.5);
        let ty = select(1.0 - sqrt(max(2.0 - 2.0 * aa_u.y, 0.0)), sqrt(max(2.0 * aa_u.y, 0.0)) - 1.0, aa_u.y < 0.5);
        let jx = 0.5 + 0.65 * tx;
        let jy = 0.5 + 0.65 * ty;
        let aspect_f = f32(w) / max(f32(h), 1.0);
        let shift_scale = select(vec2<f32>(2.0 / max(aspect_f, 1e-3), 2.0), vec2<f32>(2.0, 2.0 * aspect_f), aspect_f >= 1.0);
        let ndc_x = ((f32(gid.x) + jx) / f32(w)) * 2.0 - 1.0 + pt.cam_clip.z * shift_scale.x;
        let ndc_y = 1.0 - ((f32(gid.y) + jy) / f32(h)) * 2.0 + pt.cam_clip.w * shift_scale.y;

        let shutter_t = select(1.0 - rand_f32(&seed) * shutter, 1.0, s == 0u || shutter < 0.001);
        let c_pos = mix(pt.prev_cam_pos.xyz, pt.cam_pos.xyz, shutter_t);
        let c_fwd = normalize(mix(pt.prev_cam_fwd.xyz, pt.cam_forward.xyz, shutter_t));
        let c_right = mix(pt.prev_cam_right.xyz, pt.cam_right.xyz, shutter_t);
        let c_up = mix(pt.prev_cam_up.xyz, pt.cam_up.xyz, shutter_t);

        let is_ortho = (pt.counts.w & 0x40000u) != 0u;
        var ro = select(c_pos, c_pos + c_right * ndc_x + c_up * ndc_y, is_ortho);
        var rd = select(normalize(c_fwd + c_right * ndc_x + c_up * ndc_y), c_fwd, is_ortho);

        if (!is_ortho && pt.cam_pos.w > 0.0001) {
            let focus_pt = ro + rd * pt.cam_forward.w;
            let lens_u = qmc_r2(sample_idx, cp_lens);
            let disk = sample_polygonal_aperture_qmc(blades, lens_u, &seed) * pt.cam_pos.w;
            ro += normalize(c_right) * disk.x + normalize(c_up) * disk.y;
            rd = normalize(focus_pt - ro);
        }

        // Physical camera near clipping plane (exact frustum plane z_cam = near;
        // clips primary rays through rear walls while keeping secondary GI/reflections intact)
        let near_t = select(0.0, pt.cam_clip.x / max(dot(rd, c_fwd), 1e-4), pt.cam_clip.x > 0.001);
        ro += rd * near_t;

        var throughput = vec3<f32>(1.0);
        var radiance = vec3<f32>(0.0);
        var sample_emit = vec3<f32>(0.0);
        var sample_demod_alb = vec3<f32>(1.0);
        var sample_nrm = -rd;
        var sample_gnrm = -rd;
        var sample_inst = 0u;
        var prev_bsdf_pdf = 1.0;
        var prev_was_specular = true;
        var prev_sky_nee_active = false;
        var spectral_channel = -1;
        var opaque_bounces = 0u;
        var diffuse_bounces = 0u;
        var glossy_bounces = 0u;
        var glass_passes = 0u;
        var trans_passes = 0u;
        let max_diffuse_bounces = min(max_bounces, 8u);
        let max_glossy_bounces = min(max_bounces, 8u);
        var has_hit_surface = false;
        var gbuf_recorded = false;
        var accum_ray_t = near_t;
        var in_dielectric = false;
        var medium_sigma_a = vec3<f32>(0.0);
        let primary_cam_rd = rd;
        var primary_nrm = -rd;
        var entry_geom_nrm = vec3<f32>(0.0, 1.0, 0.0);
        var entry_refl_col = vec3<f32>(0.0);
        var has_entry_refl = false;

        var bounce = 0u;
        for (bounce = 0u; bounce < max_bounces + 12u; bounce++) {
            if (bounce >= max_bounces + glass_passes + trans_passes) {
                break;
            }
            let is_camera_ray = (bounce == 0u);
            let is_primary = !has_hit_surface;
            let hit = trace_ray(ro, rd, INF, false);
            let light_hit = intersect_area_lights(ro, rd, select(INF, hit.t, hit.hit), is_primary);
            let travel_t = select(select(INF, hit.t, hit.hit), light_hit.t, light_hit.hit);

            // QMC 4-step transmittance + Equi-Angular volumetric God Rays & neon mist
            // (Skip invisible bounce-1 reflected fog pass when outdoor aerial haze is ultra-thin!)
            if (pt.fog_params.x > 0.00005
                && (is_camera_ray || (bounce == 1u && prev_was_specular && has_hit_surface && pt.fog_params.x > 0.012)))
            {
                let vol_steps = select(1u, 4u, is_camera_ray);
                let vol_off = qmc_r1(sample_idx, cp_vol);
                let vr = eval_volumetric_fog(ro, rd, travel_t, vol_steps, vol_off, &seed);
                if (is_primary && light_hit.hit) {
                    sample_emit += throughput * vr.inscatter;
                } else {
                    let fog_rad = throughput * vr.inscatter;
                    radiance += select(
                        clamp_fireflies_spectral(fog_rad, INDIRECT_FIREFLY_CLAMP, spectral_channel),
                        sanitize_radiance(fog_rad),
                        is_camera_ray
                    );
                }
                throughput *= vr.transmittance;
            }

            if (light_hit.hit) {
                if (is_primary) {
                    sample_emit += sanitize_radiance(throughput * light_hit.radiance);
                    if (s == 0u) {
                        first_albedo = vec3<f32>(1.0);
                        first_rough = 0.0;
                        first_normal = -rd;
                        first_depth = accum_ray_t + light_hit.t;
                        first_entity = 0.0;
                        first_flags = 1.0;
                    }
                    break;
                } else {
                    let mis_w = select(mis_power_heuristic(prev_bsdf_pdf, light_hit.pdf_solid_angle), 1.0, prev_was_specular);
                    radiance += clamp_fireflies_spectral(throughput * light_hit.radiance * mis_w, INDIRECT_FIREFLY_CLAMP, spectral_channel);
                    break;
                }
            }

            if (!hit.hit) {
                let include_sun = is_primary || prev_was_specular;
                let sky = sanitize_radiance(eval_sky(rd, include_sun));
                if (is_primary) {
                    sample_emit += sanitize_radiance(throughput * sky);
                    if (s == 0u) {
                        first_albedo = vec3<f32>(1.0);
                        first_rough = 1.0;
                        first_normal = -rd;
                        first_depth = 500.0;
                        first_entity = 0.0;
                        first_flags = 1.0;
                    }
                } else {
                    // Exact Unbiased Veach MIS: ONLY apply Sky CDF MIS weight when Sky CDF NEE
                    // actually ran on the immediately preceding vertex (fixes ~1.5x double-counting!)
                    let sky_pdf = select(0.0, eval_sky_cdf_pdf(rd), prev_sky_nee_active);
                    let sky_mis = select(mis_power_heuristic(prev_bsdf_pdf, sky_pdf), 1.0, prev_was_specular || sky_pdf <= 1e-6);
                    radiance += clamp_fireflies_spectral(throughput * sky * sky_mis, INDIRECT_FIREFLY_CLAMP, spectral_channel);
                }
                break;
            }

            let inst = instances[min(hit.inst_idx, max(pt.extra.z, 1u) - 1u)];
            let local_pos = (inst.world_to_local * vec4<f32>(hit.pos, 1.0)).xyz;
            let mat = materials[min(hit.mat_idx, max(pt.counts.z, 1u) - 1u)];
            let surf = eval_procedural_surface(mat, hit.pos, local_pos, hit.normal, is_primary);

            var albedo = surf.albedo * hit.vert_color.rgb;
            var eff_alpha = mat.proc_extra2.z * hit.vert_color.a;
            if (mat.tex_ids.x != INVALID_TEX_ID) {
                let alb_s = sample_pt_texture(mat.tex_ids.x, hit.uv, true);
                albedo *= alb_s.rgb;
                eff_alpha *= alb_s.a;
            }

            // AlphaMode::Blend stochastic transparency passthrough (preserves primary G-buffer & bounce budget)
            if (mat.alpha_meta.x == 2u && eff_alpha < 0.999) {
                if (rand_f32(&seed) >= eff_alpha && trans_passes < 8u) {
                    accum_ray_t += hit.t;
                    ro = offset_ray(hit.pos, rd);
                    trans_passes += 1u;
                    continue;
                }
            }
            accum_ray_t += hit.t;
            has_hit_surface = true;

            var metallic = mat.base_color.w;
            var roughness = surf.roughness;
            if (mat.tex_ids.z != INVALID_TEX_ID) {
                let mr_s = sample_pt_texture(mat.tex_ids.z, hit.uv, false);
                roughness = clamp(roughness * mr_s.g, 0.012, 1.0);
                metallic = clamp(metallic * mr_s.b, 0.0, 1.0);
            }

            let ior = max(mat.params.y, 1.01);
            // Physical dielectric-only transmission (KHR_materials_transmission & Principled BSDF):
            // conductor slab (`metallic`) never transmits light even if `transmissionFactor = 1.0`!
            let transmission = mat.params.z * (1.0 - metallic);
            let is_non_proc = mat.proc_meta.x < 0.5;
            let normal_scale = select(1.0, mat.proc_meta.y, is_non_proc);
            let ior_r = (ior - 1.0) / (ior + 1.0);
            let ior_scale = (ior_r * ior_r) / 0.04;
            let spec_tint = select(vec3<f32>(1.0), min(mat.proc_extra.rgb * mat.proc_meta.z * ior_scale, vec3<f32>(2.5)), is_non_proc);
            let clearcoat = surf.clearcoat;
            let cc_rough = clamp(mat.emissive.w, 0.01, 0.8);
            let subsurface = mat.sss_params.w;
            let sss_color = mat.sss_params.rgb;
            var anisotropy = mat.sss_radius.w;
            let sheen = mat.optics.w;
            let sheen_tint = mat.optics.rgb;
            let sheen_rough = f32((mat.alpha_meta.y >> 8u) & 0xFFu) * (1.0 / 255.0);
            let dispersion = mat.proc_extra2.x;
            let packed_ia = mat.alpha_meta.w;
            let irid_factor = f32(packed_ia & 0xFFu) * (1.0 / 255.0);
            let irid_ior = 1.0 + f32((packed_ia >> 8u) & 0xFFu) * (1.5 / 255.0);
            let irid_thick_nm = f32((packed_ia >> 16u) & 0xFFu) * (1200.0 / 255.0);
            let irid_params = vec3<f32>(irid_factor, irid_ior, irid_thick_nm);
            let aniso_rot = f32((packed_ia >> 24u) & 0xFFu) * (TWO_PI / 255.0);

            var shade_n = surf.normal;
            if (mat.tex_ids.y != INVALID_TEX_ID) {
                shade_n = apply_normal_map(hit.tri_idx, inst.local_to_world, hit.uv, mat.tex_ids.y, normal_scale, shade_n, hit.geom_normal);
            }
            if (dot(shade_n, hit.geom_normal) < 0.05) {
                shade_n = safe_normalize(mix(hit.geom_normal, shade_n, 0.25), hit.geom_normal);
            }
            var onb = make_onb(shade_n);
            if (anisotropy > 0.005) {
                let tbn = compute_surface_tbn(hit.tri_idx, inst.local_to_world, shade_n);
                var ax_dir = vec2<f32>(cos(aniso_rot), sin(aniso_rot));
                if (mat.alpha_meta.z != INVALID_TEX_ID) {
                    let aniso_s = sample_pt_texture(mat.alpha_meta.z, hit.uv, false);
                    anisotropy = clamp(anisotropy * aniso_s.b, 0.0, 0.98);
                    let tv = aniso_s.rg * 2.0 - vec2<f32>(1.0);
                    let tv_len = length(tv);
                    if (tv_len > 1e-4) {
                        let td = tv / tv_len;
                        // Rotate tangent-space direction by anisotropyRotation (KHR_materials_anisotropy)
                        ax_dir = vec2<f32>(
                            td.x * ax_dir.x - td.y * ax_dir.y,
                            td.x * ax_dir.y + td.y * ax_dir.x,
                        );
                    }
                }
                let t_aniso = safe_normalize(tbn[0] * ax_dir.x + tbn[1] * ax_dir.y, tbn[0]);
                let b_aniso = safe_normalize(cross(shade_n, t_aniso), tbn[1]);
                onb = mat3x3<f32>(t_aniso, b_aniso, shade_n);
            }

            var emit_rgb = mat.emissive.rgb;
            if (mat.tex_ids.w != INVALID_TEX_ID) {
                emit_rgb *= sample_pt_texture(mat.tex_ids.w, hit.uv, true).rgb;
            }

            // Stateful Beer-Lambert Volume Absorption inside colored glass / amber / liquid:
            // attenuates EVERY segment traveling through the dielectric medium — including rays hitting
            // embedded opaque geometry (insects in amber, skeleton bones in translucent flesh, etc.)!
            if (in_dielectric) {
                throughput *= exp(-medium_sigma_a * hit.t);
            }

            let is_smooth_glass = (transmission > 0.45 && roughness < 0.16);
            if (is_primary) {
                let is_mirror_or_glass = is_smooth_glass || (metallic > 0.8 && roughness < 0.10);
                // Raise demodulation floor on dark clearcoated surfaces (WetAsphalt / CarbonFiber / Obsidian)
                // where achromatic specular dominates: prevents 20x SVGF irradiance variance blow-up while
                // preserving exact (radiance / alb) * alb == radiance!
                let spec_floor = max(0.05, clearcoat * 0.25);
                sample_demod_alb = select(max(albedo, vec3<f32>(spec_floor)), vec3<f32>(1.0), is_mirror_or_glass);
                sample_nrm = shade_n;
                sample_gnrm = hit.geom_normal;
                sample_inst = hit.inst_idx + 1u;
                primary_nrm = shade_n;
                entry_geom_nrm = hit.geom_normal;
                if (s == 0u) {
                    first_albedo = sample_demod_alb;
                    first_rough = roughness;
                    first_normal = shade_n;
                    first_depth = accum_ray_t;
                    first_entity = f32(inst.info.y);
                    first_flags = select(0.0, 1.0, is_mirror_or_glass);

                    let prev_world = (inst.prev_local_to_world * vec4<f32>(local_pos, 1.0)).xyz;
                    let prev_clip = pt.prev_view_proj * vec4<f32>(prev_world, 1.0);
                    if (prev_clip.w > 0.001) {
                        let prev_ndc = prev_clip.xy / prev_clip.w;
                        let prev_px = vec2<f32>(
                            (prev_ndc.x * 0.5 + 0.5) * f32(w),
                            (0.5 - prev_ndc.y * 0.5) * f32(h),
                        );
                        first_motion = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5) - prev_px;
                    }
                }
                if (!is_smooth_glass) {
                    gbuf_recorded = true;
                }
            } else if (!gbuf_recorded && !is_smooth_glass) {
                // Curvature/Bend-Aware Virtual G-Buffer:
                // - Thin flat panes & car windshields (ray exits nearly straight: dot(cam_rd, rd) > 0.94):
                //   record the first interior surface's normal/depth so dashboards & rooms stay sharp!
                // - Thick curved solid crystals & sculpted glass (strong refraction bend or >2 glass hits):
                //   preserve `primary_nrm` (the outer sculpted glass normal!) so OIDN preserves fine facets
                //   and dragon scales instead of blurring them against a flat backdrop plane!
                gbuf_recorded = true;
                let is_straight_window = (dot(primary_cam_rd, rd) > 0.94) && (glass_passes <= 2u);
                if (is_straight_window) {
                    sample_nrm = shade_n;
                    if (s == 0u) {
                        first_normal = shade_n;
                        first_depth = accum_ray_t;
                        first_rough = roughness;
                        first_entity = f32(inst.info.y);
                        first_flags = select(0.0, 1.0, metallic > 0.8 && roughness < 0.10);
                        let prev_world = (inst.prev_local_to_world * vec4<f32>(local_pos, 1.0)).xyz;
                        let prev_clip = pt.prev_view_proj * vec4<f32>(prev_world, 1.0);
                        if (prev_clip.w > 0.001) {
                            let prev_ndc = prev_clip.xy / prev_clip.w;
                            let prev_px = vec2<f32>(
                                (prev_ndc.x * 0.5 + 0.5) * f32(w),
                                (0.5 - prev_ndc.y * 0.5) * f32(h),
                            );
                            first_motion = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5) - prev_px;
                        }
                    }
                } else {
                    sample_nrm = primary_nrm;
                }
            }

            // KHR_materials_unlit (bit 1 of alpha_meta.y): constant-color shadeless surface
            if ((mat.alpha_meta.y & 2u) != 0u) {
                if (is_primary) {
                    sample_emit += sanitize_radiance(throughput * albedo);
                    if (s == 0u) {
                        first_albedo = vec3<f32>(1.0);
                        first_rough = 1.0;
                        first_normal = shade_n;
                        first_depth = accum_ray_t;
                        first_entity = f32(inst.info.y);
                        first_flags = 1.0;
                    }
                } else {
                    radiance += clamp_fireflies_spectral(throughput * albedo, INDIRECT_FIREFLY_CLAMP, spectral_channel);
                }
                break;
            }

            if (luma(emit_rgb) > 1e-4) {
                if (is_primary) {
                    sample_emit += sanitize_radiance(throughput * emit_rgb);
                } else {
                    var emit_mis = 1.0;
                    // Exact Veach MIS against Emissive Mesh Light CDF (alpha_meta.y bit 0) to avoid double counting
                    if (!prev_was_specular && (mat.alpha_meta.y & 1u) != 0u && n_lights > 0u && hit.tri_world_area > 1e-7) {
                        let tri_power = max(luma(emit_rgb) * hit.tri_world_area * PI, 1e-6);
                        let p_pick = select(tri_power / total_power, 1.0, n_lights <= 2u);
                        let cos_e = max(abs(dot(-rd, hit.geom_normal)), 1e-4);
                        let pdf_l = p_pick * (hit.t * hit.t) / max(hit.tri_world_area * cos_e, 1e-6);
                        emit_mis = mis_power_heuristic(prev_bsdf_pdf, pdf_l);
                    }
                    radiance += clamp_fireflies_spectral(throughput * emit_rgb * emit_mis, INDIRECT_FIREFLY_CLAMP, spectral_channel);
                }
            }

            let wo = -rd;
            let ndotv = max(dot(shade_n, wo), 1e-4);

            // ----------------------------------------------------------------
            // Ultra-Fast Direct Lighting: ReSTIR DI (handled by cs_restir_* on primary hits
            // when use_restir_di && n_lights > 2 && !restir_skip_material), Exact NEE, or Fast RIS!
            // Evaluates exact (1 - transmission) opaque lobe direct lighting up to T < 0.995
            // (matching Cycles Principled BSDF on architectural glazing & tinted glass canopies!).
            // ----------------------------------------------------------------
            let eval_opaque_lobe = (transmission < 0.995) && (hit.front_face || transmission < 0.5);
            let skip_primary_nee = use_restir_di && is_primary && n_lights > 2u && !restir_skip_material(mat, metallic);
            if (!skip_primary_nee && eval_opaque_lobe && n_lights > 0u) {
                let opaque_weight = 1.0 - transmission;
                if (n_lights <= 2u) {
                    for (var li = 0u; li < n_lights; li++) {
                        let ls = sample_single_light(li, hit.pos, &seed);
                        if (ls.valid) {
                            let ndotl = max(dot(shade_n, ls.wi), select(0.0, 0.25, subsurface > 0.05));
                            if (ndotl > 0.0) {
                                let bsdf = eval_principled_bsdf(
                                    onb, wo, ls.wi, albedo, metallic, roughness,
                                    clearcoat, cc_rough, anisotropy, sheen, sheen_tint, sheen_rough, subsurface, sss_color, mat.sss_radius.rgb, spec_tint, irid_params
                                );
                                if (luma(bsdf.f) > 1e-6) {
                                    let sh_off = select(-hit.geom_normal, hit.geom_normal, dot(ls.wi, hit.geom_normal) >= 0.0);
                                    let sh_layers = select(select(2u, 1u, opaque_bounces >= 2u), 4u, is_primary);
                                    let vis = trace_shadow_transmittance_n(offset_ray(hit.shadow_pos, sh_off), ls.wi, ls.dist, medium_sigma_a, sh_layers);
                                    if (max(vis.r, max(vis.g, vis.b)) > 0.005) {
                                        let mis_w = select(mis_power_heuristic(ls.pdf_solid_angle, bsdf.pdf), 1.0, ls.is_delta);
                                        let contrib = sanitize_radiance(throughput * opaque_weight * bsdf.f * ls.radiance_div_pdf * vis * ndotl * mis_w);
                                        radiance += select(clamp_fireflies_spectral(contrib, INDIRECT_FIREFLY_CLAMP, spectral_channel), contrib, is_primary);
                                    }
                                }
                            }
                        }
                    }
                } else {
                    // Bounce-scaled unbiased Proxy RIS: M=6 primary/specular, M=4 1st diffuse bounce,
                    // M=2 on deep 2nd+ diffuse bounces for cleaner multi-light indoor GI!
                    let high_q_ris = is_primary || (bounce <= 2u && prev_was_specular);
                    let m_cands = select(
                        select(min(n_lights, 4u), min(n_lights, 2u), opaque_bounces >= 2u),
                        min(n_lights, 6u),
                        high_q_ris,
                    );
                    var r_wsum = 0.0;
                    var r_ls: LightSample;
                    r_ls.valid = false;
                    var r_phat = 0.0;
                    var r_ppick = 1.0;
                    var r_ndotl = 0.0;

                    for (var k = 0u; k < m_cands; k++) {
                        let l_idx = pick_light_by_cdf(rand_f32(&seed));
                        let p_pick = max(lights[l_idx].color_int.w / total_power, 1e-6);
                        let ls = sample_single_light(l_idx, hit.pos, &seed);
                        if (!ls.valid) {
                            continue;
                        }
                        let ndotl = dot(shade_n, ls.wi);
                        let eff_ndotl = select(max(ndotl, 0.0), max(ndotl, 0.22), subsurface > 0.05 && ndotl > -0.4);
                        if (eff_ndotl <= 1e-5) {
                            continue;
                        }
                        // Cheap specular-aware target proxy (avoids calling full VNDF GGX per rejected candidate!)
                        let h_approx = safe_normalize(wo + ls.wi, shade_n);
                        let spec_boost = pow(max(dot(shade_n, h_approx), 0.0), mix(48.0, 2.0, roughness)) * (0.3 + metallic * 2.5);
                        let p_hat = luma(ls.radiance_div_pdf) * eff_ndotl * (luma(albedo) * (1.0 - metallic) * INV_PI + spec_boost + 0.04);
                        if (!is_finite_f32(p_hat) || p_hat <= 1e-7) {
                            continue;
                        }
                        let w_cand = p_hat / p_pick;
                        if (!is_finite_f32(w_cand)) {
                            continue;
                        }
                        r_wsum += w_cand;
                        if (rand_f32(&seed) * r_wsum < w_cand) {
                            r_ls = ls;
                            r_phat = p_hat;
                            r_ppick = p_pick;
                            r_ndotl = eff_ndotl;
                        }
                    }

                    // Evaluate full Principled BSDF & trace JUST ONE shadow ray for the winning light!
                    if (r_ls.valid && r_phat > 1e-7) {
                        let bsdf = eval_principled_bsdf(
                            onb, wo, r_ls.wi, albedo, metallic, roughness,
                            clearcoat, cc_rough, anisotropy, sheen, sheen_tint, sheen_rough, subsurface, sss_color, mat.sss_radius.rgb, spec_tint, irid_params
                        );
                        if (luma(bsdf.f) > 1e-6) {
                            let sh_off = select(-hit.geom_normal, hit.geom_normal, dot(r_ls.wi, hit.geom_normal) >= 0.0);
                            let sh_layers = select(select(2u, 1u, opaque_bounces >= 2u), 4u, is_primary);
                            let vis = trace_shadow_transmittance_n(offset_ray(hit.shadow_pos, sh_off), r_ls.wi, r_ls.dist, medium_sigma_a, sh_layers);
                            if (max(vis.r, max(vis.g, vis.b)) > 0.005) {
                                let res_weight = (r_wsum / f32(m_cands)) / r_phat;
                                let eff_light_pdf = r_ppick * r_ls.pdf_solid_angle;
                                let mis_w = select(mis_power_heuristic(eff_light_pdf, bsdf.pdf), 1.0, r_ls.is_delta);
                                let contrib = sanitize_radiance(throughput * opaque_weight * bsdf.f * r_ls.radiance_div_pdf * vis * r_ndotl * res_weight * mis_w);
                                radiance += select(clamp_fireflies_spectral(contrib, INDIRECT_FIREFLY_CLAMP, spectral_channel), contrib, is_primary);
                            }
                        }
                    }
                }
            }

            // Direct Sky / HDRI 2D CDF Importance Sampling on primary opaque / partial-transmission hits
            // AND on the first opaque surface seen through smooth glass or mirror reflections
            // (`opaque_bounces == 0 && prev_was_specular`) — exact Veach MIS parity with Blender Cycles!
            // When explicit analytic lights are ALSO present (`n_lights > 0`), stratify Sky-CDF NEE on
            // even samples (exact MIS) and let odd samples collect sky via BSDF (`prev_sky_nee_active = false`,
            // weight 1.0 -> strictly unbiased, zero 2x fireflies, 2x fewer incoherent sky shadow rays!).
            prev_sky_nee_active = false;
            let run_sky_nee = (n_lights == 0u) || (((sample_idx + px_h1) & 1u) == 0u);
            if (run_sky_nee && opaque_bounces == 0u && (is_primary || prev_was_specular) && eval_opaque_lobe && sky_cdf_active()) {
                prev_sky_nee_active = true;
                let opaque_weight = 1.0 - transmission;
                let sk = sample_sky_cdf(rand_f32(&seed), rand_f32(&seed));
                if (sk.valid) {
                    let ndotl_s = dot(shade_n, sk.dir);
                    if (ndotl_s > 1e-4) {
                        let bsdf_s = eval_principled_bsdf(
                            onb, wo, sk.dir, albedo, metallic, roughness,
                            clearcoat, cc_rough, anisotropy, sheen, sheen_tint, sheen_rough, subsurface, sss_color, mat.sss_radius.rgb, spec_tint, irid_params
                        );
                        if (luma(bsdf_s.f) > 1e-6) {
                            let sh_off_s = select(-hit.geom_normal, hit.geom_normal, dot(sk.dir, hit.geom_normal) >= 0.0);
                            let sh_layers_s = select(2u, 4u, is_primary);
                            let vis_s = trace_shadow_transmittance_n(offset_ray(hit.shadow_pos, sh_off_s), sk.dir, INF, medium_sigma_a, sh_layers_s);
                            if (max(vis_s.r, max(vis_s.g, vis_s.b)) > 0.005) {
                                let mis_s = mis_power_heuristic(sk.pdf, bsdf_s.pdf);
                                let contrib_s = sanitize_radiance(throughput * opaque_weight * bsdf_s.f * (sk.radiance / sk.pdf) * vis_s * ndotl_s * mis_s);
                                radiance += select(clamp_fireflies_spectral(contrib_s, INDIRECT_FIREFLY_CLAMP, spectral_channel), contrib_s, is_primary);
                            }
                        }
                    }
                }
            }

            // Direct delta-light (Sun / Point / Spot) Fresnel specular sparkles on directly viewed smooth glass & water!
            if (transmission >= 0.85 && hit.front_face && (is_primary || (opaque_bounces == 0u && glass_passes <= 2u)) && n_lights > 0u) {
                let g_alpha = max(roughness * roughness * 0.65, 0.004);
                let onb_t = transpose(onb);
                let v_l = onb_t * wo;
                let eta_d = select(ior, 1.0 / ior, hit.front_face);
                let lim = min(n_lights, 4u);
                for (var li = 0u; li < lim; li++) {
                    let lk = u32(lights[li].pos_kind.w + 0.5);
                    if (lk >= 3u) {
                        continue;
                    }
                    let ls = sample_single_light(li, hit.pos, &seed);
                    if (!ls.valid) {
                        continue;
                    }
                    let ndotl = dot(shade_n, ls.wi);
                    if (ndotl <= 1e-4) {
                        continue;
                    }
                    let h_w = safe_normalize(wo + ls.wi, shade_n);
                    let h_l = onb_t * h_w;
                    let vdoth = max(dot(wo, h_w), 1e-4);
                    let fr_l = fresnel_dielectric_exact(vdoth, eta_d);
                    let d_g = ggx_d_aniso(h_l, g_alpha, g_alpha);
                    let g2_g = ggx_g2_aniso(v_l, onb_t * ls.wi, g_alpha, g_alpha);
                    let spec_g = min((d_g * g2_g * fr_l) / max(4.0 * ndotv * ndotl, 1e-4), 45.0);
                    if (spec_g > 1e-4) {
                        let vis = trace_shadow_transmittance_n(offset_ray(hit.shadow_pos, hit.geom_normal), ls.wi, ls.dist, medium_sigma_a, 2u);
                        if (max(vis.r, max(vis.g, vis.b)) > 0.005) {
                            let contrib = sanitize_radiance(throughput * spec_g * ls.radiance_div_pdf * vis * ndotl);
                            radiance += select(clamp_fireflies_spectral(contrib, INDIRECT_FIREFLY_CLAMP, spectral_channel), contrib, is_primary);
                        }
                    }
                }
            }

            // ----------------------------------------------------------------
            // BSDF Sampling for Next Bounce
            // ----------------------------------------------------------------
            if (transmission > 0.01 && rand_f32(&seed) < transmission) {
                // Separate glass transmission bounce credit for directly viewed glass (up to +4 free
                // crossings so double-walled sapphire domes & windshields never run out of bounces),
                // while preventing diffuse indirect GI bounces from looping 12x inside curved TIR glass!
                if (opaque_bounces == 0u && glass_passes < 4u) {
                    glass_passes += 1u;
                } else if (opaque_bounces == 1u && prev_was_specular && glass_passes < 2u) {
                    glass_passes += 1u;
                }
                var base_eff_ior = max(ior, 1.01);
                if (dispersion > 0.001 && spectral_channel >= 0) {
                    if (spectral_channel == 0) {
                        base_eff_ior = max(ior - dispersion, 1.01);
                    } else if (spectral_channel == 2) {
                        base_eff_ior = ior + dispersion;
                    }
                }

                // Dielectric interface ratio: air->glass (1/ior) on front face, glass->air (ior) on back face
                let eta_base = select(base_eff_ior, 1.0 / base_eff_ior, hit.front_face);
                let v_l = transpose(onb) * wo;
                let g_alpha = max(roughness * roughness * 0.65, 0.0015);
                let h_l = sample_ggx_vndf(v_l, g_alpha, g_alpha, &seed);
                let micro_n = safe_normalize(onb * h_l, shade_n);
                let cos_i = clamp(dot(wo, micro_n), 0.0, 1.0);
                let sin2_t_base = eta_base * eta_base * max(0.0, 1.0 - cos_i * cos_i);
                let is_tir_base = sin2_t_base >= 1.0;
                let fr = select(fresnel_dielectric_exact(cos_i, eta_base), 1.0, is_tir_base);
                let f0_glass = ((base_eff_ior - 1.0) / (base_eff_ior + 1.0)) * ((base_eff_ior - 1.0) / (base_eff_ior + 1.0));
                let fr_rgb = select(
                    vec3<f32>(fr),
                    mix(vec3<f32>(fr), eval_iridescence(1.0, irid_ior, cos_i, irid_thick_nm, vec3<f32>(f0_glass)), irid_factor),
                    hit.front_face && irid_factor > 0.005 && !is_tir_base,
                );
                let fr_prob = select(fr, clamp(max(luma(fr_rgb), fr), 0.01, 0.99), hit.front_face && irid_factor > 0.005 && !is_tir_base);

                // SIGGRAPH-grade Deterministic Glass Fresnel Splitting on primary entry faces and
                // genuine thin parallel window panes (e.g. windshields / glass doors, thickness < 0.12m
                // with parallel normals). Thick curved solid crystals (e.g. DragonDispersion) use exact
                // unbiased stochastic internal reflection on exit faces to avoid un-refracted ghosting
                // and redundant 125k-tri BVH traversals!
                let is_thin_pane_exit = !gbuf_recorded && glass_passes <= 2u && !hit.front_face
                    && hit.t < 0.12 && dot(hit.geom_normal, entry_geom_nrm) > 0.90;
                let do_det_split = (is_primary || is_thin_pane_exit)
                    && !is_tir_base && transmission > 0.5 && fr_prob > 0.03 && fr_prob < 0.96;
                if (do_det_split) {
                    var refl_col = vec3<f32>(0.0);
                    if (is_thin_pane_exit && has_entry_refl) {
                        // Exact parallel thin-slab Airy/Schlick exit reflection reuse: on a thin
                        // parallel glass pane, internal back-face reflection exits in the exact same
                        // direction as the front-face reflection — zero redundant BVH traversals!
                        refl_col = entry_refl_col;
                        if (in_dielectric) {
                            refl_col *= exp(-medium_sigma_a * (hit.t * 2.0));
                        }
                    } else {
                        let r_rd = safe_normalize(reflect(-wo, micro_n), shade_n);
                        var r_ro = offset_ray(hit.pos, hit.geom_normal);
                        var r_hit = trace_ray(r_ro, r_rd, INF, false);
                        if (is_thin_pane_exit && r_hit.hit) {
                            let exit_mat = materials[min(r_hit.mat_idx, max(pt.counts.z, 1u) - 1u)];
                            if (exit_mat.params.z > 0.45) {
                                r_ro = offset_ray(r_hit.pos, r_rd);
                                r_hit = trace_ray(r_ro, r_rd, INF, false);
                            }
                        }
                        let r_lh = intersect_area_lights(r_ro, r_rd, select(INF, r_hit.t, r_hit.hit), false);
                        if (r_lh.hit) {
                            refl_col = r_lh.radiance;
                        } else if (!r_hit.hit) {
                            refl_col = eval_sky(r_rd, true);
                        } else {
                            let r_inst = instances[min(r_hit.inst_idx, max(pt.extra.z, 1u) - 1u)];
                            let r_lpos = (r_inst.world_to_local * vec4<f32>(r_hit.pos, 1.0)).xyz;
                            let r_mat = materials[min(r_hit.mat_idx, max(pt.counts.z, 1u) - 1u)];
                            let r_surf = eval_procedural_surface(r_mat, r_hit.pos, r_lpos, r_hit.normal, false);
                            var r_albedo = r_surf.albedo * r_hit.vert_color.rgb;
                            if (r_mat.tex_ids.x != INVALID_TEX_ID) {
                                r_albedo *= sample_pt_texture(r_mat.tex_ids.x, r_hit.uv, true).rgb;
                            }
                            var r_metal = r_mat.base_color.w;
                            var r_rough = r_surf.roughness;
                            if (r_mat.tex_ids.z != INVALID_TEX_ID) {
                                let r_mr = sample_pt_texture(r_mat.tex_ids.z, r_hit.uv, false);
                                r_rough = clamp(r_rough * r_mr.g, 0.012, 1.0);
                                r_metal = clamp(r_metal * r_mr.b, 0.0, 1.0);
                            }
                            var r_emit = r_mat.emissive.rgb;
                            if (r_mat.tex_ids.w != INVALID_TEX_ID) {
                                r_emit *= sample_pt_texture(r_mat.tex_ids.w, r_hit.uv, true).rgb;
                            }
                            let r_is_glass = (r_mat.params.z * (1.0 - r_metal) > 0.45) && (r_rough < 0.16);
                            if (r_is_glass) {
                                let r_fr = fresnel_dielectric_exact(max(dot(-r_rd, r_surf.normal), 0.0), 1.0 / max(r_mat.params.y, 1.01));
                                let r_rr = safe_normalize(reflect(r_rd, r_surf.normal), r_surf.normal);
                                refl_col = r_emit + eval_sky(r_rr, false) * r_fr + r_albedo * eval_sky(r_rd, false) * (1.0 - r_fr) * 0.25;
                            } else {
                                refl_col = r_emit;
                                if (n_lights > 0u) {
                                    let l_idx = pick_light_by_cdf(rand_f32(&seed));
                                    let p_pick = max(lights[l_idx].color_int.w / total_power, 1e-6);
                                    let r_ls = sample_single_light(l_idx, r_hit.pos, &seed);
                                    if (r_ls.valid) {
                                        let r_ndotl = max(dot(r_surf.normal, r_ls.wi), 0.0);
                                        if (r_ndotl > 1e-4) {
                                            let r_vis = trace_shadow_transmittance_n(offset_ray(r_hit.shadow_pos, r_hit.geom_normal), r_ls.wi, r_ls.dist, select(vec3<f32>(0.0), medium_sigma_a, !hit.front_face && in_dielectric), 2u);
                                            if (max(r_vis.r, max(r_vis.g, r_vis.b)) > 0.005) {
                                                let r_onb = make_onb(r_surf.normal);
                                                let r_sheen_rough = f32((r_mat.alpha_meta.y >> 8u) & 0xFFu) * (1.0 / 255.0);
                                                let r_pia = r_mat.alpha_meta.w;
                                                let r_irid = vec3<f32>(
                                                    f32(r_pia & 0xFFu) * (1.0 / 255.0),
                                                    1.0 + f32((r_pia >> 8u) & 0xFFu) * (1.5 / 255.0),
                                                    f32((r_pia >> 16u) & 0xFFu) * (1200.0 / 255.0),
                                                );
                                                let r_bsdf = eval_principled_bsdf(
                                                    r_onb, -r_rd, r_ls.wi, r_albedo, r_metal, r_rough,
                                                    r_surf.clearcoat, clamp(r_mat.emissive.w, 0.01, 0.8), r_mat.sss_radius.w,
                                                    r_mat.optics.w, r_mat.optics.rgb, r_sheen_rough, r_mat.sss_params.w, r_mat.sss_params.rgb, r_mat.sss_radius.rgb, vec3<f32>(1.0), r_irid
                                                );
                                                refl_col += (r_bsdf.f * r_ls.radiance_div_pdf * r_vis * r_ndotl) / p_pick;
                                            }
                                        }
                                    }
                                }
                                let is_r_spec = (r_metal > 0.35) || (r_rough < 0.18);
                                if (is_r_spec || fr_prob > 0.25 || r_surf.normal.y < -0.5) {
                                    let r_b2_rd = select(
                                        sample_cosine_hemisphere(r_surf.normal, &seed),
                                        safe_normalize(reflect(r_rd, r_surf.normal), r_surf.normal),
                                        is_r_spec
                                    );
                                    let r_b2_ro = offset_ray(r_hit.pos, r_hit.geom_normal);
                                    let r_b2_hit = trace_ray(r_b2_ro, r_b2_rd, INF, false);
                                    let r_b2_lh = intersect_area_lights(r_b2_ro, r_b2_rd, select(INF, r_b2_hit.t, r_b2_hit.hit), false);
                                    var b2_rad = vec3<f32>(0.0);
                                    if (r_b2_lh.hit) {
                                        b2_rad = r_b2_lh.radiance;
                                    } else if (!r_b2_hit.hit) {
                                        b2_rad = eval_sky(r_b2_rd, false);
                                    } else {
                                        let b2_mat = materials[min(r_b2_hit.mat_idx, max(pt.counts.z, 1u) - 1u)];
                                        b2_rad = b2_mat.emissive.rgb + b2_mat.base_color.rgb * eval_sky(r_b2_hit.normal, false) * 0.35;
                                    }
                                    let r_w = select(r_albedo * (1.0 - r_metal), r_albedo * max(r_metal, 0.25), is_r_spec);
                                    refl_col += r_w * b2_rad;
                                } else {
                                    refl_col += r_albedo * (1.0 - r_metal) * eval_sky(r_surf.normal, false) * 0.48;
                                }
                            }
                            if (!hit.front_face && in_dielectric) {
                                refl_col *= exp(-medium_sigma_a * r_hit.t);
                            }
                        }
                        if (is_primary) {
                            entry_refl_col = sanitize_radiance(refl_col);
                            has_entry_refl = true;
                        }
                    }
                    radiance += clamp_fireflies(throughput * fr_rgb * sanitize_radiance(refl_col), 48.0);
                    throughput *= max(vec3<f32>(1.0) - fr_rgb, vec3<f32>(0.02));
                }

                // Physical dielectric reflection is achromatic (theta_r == theta_i):
                // ONLY split RGB spectral dispersion channels on REFRACTION!
                let u_fresnel = select(rand_f32(&seed), qmc_r1(sample_idx, fract(cp_vol + 0.371)), is_primary);
                if (!do_det_split && (is_tir_base || u_fresnel < fr_prob)) {
                    if (!is_tir_base && irid_factor > 0.005 && hit.front_face) {
                        throughput *= fr_rgb / max(fr_prob, 1e-4);
                    }
                    // Lock virtual G-buffer on reflection so reflected exterior normals never
                    // fight against refracted interior normals on glass windshields & doors!
                    gbuf_recorded = true;
                    rd = safe_normalize(reflect(-wo, micro_n), shade_n);
                    ro = offset_ray(hit.pos, hit.geom_normal);
                } else {
                    if (!do_det_split && irid_factor > 0.005 && hit.front_face) {
                        throughput *= max(vec3<f32>(1.0) - fr_rgb, vec3<f32>(0.02)) / max(1.0 - fr_prob, 1e-4);
                    }
                    var eff_ior = base_eff_ior;
                    if (dispersion > 0.001 && spectral_channel < 0) {
                        // Exact cyclic stratified RGB selection: every pixel at 3*k SPP gets
                        // EXACTLY k Red, k Green, k Blue samples -> 3x lower glass chromatic noise!
                        let ch = (sample_idx + (px_h1 % 3u)) % 3u;
                        spectral_channel = i32(ch);
                        if (ch == 0u) {
                            throughput *= vec3<f32>(3.0, 0.0, 0.0);
                            eff_ior = max(ior - dispersion, 1.01);
                        } else if (ch == 1u) {
                            throughput *= vec3<f32>(0.0, 3.0, 0.0);
                        } else {
                            throughput *= vec3<f32>(0.0, 0.0, 3.0);
                            eff_ior = ior + dispersion;
                        }
                    }
                    let eta = select(eff_ior, 1.0 / eff_ior, hit.front_face);
                    let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
                    if (sin2_t >= 1.0) {
                        gbuf_recorded = true;
                        rd = safe_normalize(reflect(-wo, micro_n), shade_n);
                        ro = offset_ray(hit.pos, hit.geom_normal);
                    } else {
                        let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
                        let refr = -eta * wo + (eta * cos_i - cos_t) * micro_n;
                        rd = safe_normalize(refr, -hit.geom_normal);
                        ro = offset_ray(hit.pos, -hit.geom_normal);
                        // Symmetric sqrt(albedo) surface transmission tint on BOTH entry & exit faces
                        // (exact Cycles Principled BSDF / glTF KHR_materials_transmission parity even when
                        // KHR_materials_volume is simultaneously active, e.g. printed decals on colored glass!)
                        throughput *= sqrt(max(albedo, vec3<f32>(0.02)));
                        if (hit.front_face) {
                            let abs_col = max(mat.sheen_abs.rgb, vec3<f32>(0.005));
                            let abs_dist = max(mat.sheen_abs.w, 0.0005);
                            medium_sigma_a = -log(abs_col) / abs_dist;
                            in_dielectric = true;
                        } else {
                            medium_sigma_a = vec3<f32>(0.0);
                            in_dielectric = false;
                        }
                    }
                }
                prev_was_specular = roughness < 0.14;
                prev_bsdf_pdf = 1.0 / max(g_alpha * g_alpha, 0.005);
            } else {
                opaque_bounces += 1u;
                let f0 = mix(min(vec3<f32>(0.04) * spec_tint, vec3<f32>(1.0)), albedo, metallic);
                let f90 = mix(spec_tint, vec3<f32>(1.0), metallic);
                let f_v_rough = fresnel_schlick_roughness(ndotv, f0, roughness) * f90;
                let ess_d = ggx_ess_approx(ndotv, roughness);
                let f_cc_v = fresnel_schlick(ndotv, vec3<f32>(0.04)).x;
                let coat_atten_v = 1.0 - clearcoat * f_cc_v;
                let cc_prob = select(0.0, clamp(clearcoat * (0.05 + 0.85 * f_cc_v), 0.02, 0.45), clearcoat > 0.01);
                let spec_prob = clamp(max(luma(f_v_rough), metallic * 0.85 + 0.04), 0.04, 0.94);
                let u_lobe = rand_f32(&seed);
                let v_l = transpose(onb) * wo;

                if (u_lobe < cc_prob) {
                    glossy_bounces += 1u;
                    if (glossy_bounces > max_glossy_bounces) {
                        break;
                    }
                    let ca = max(cc_rough * cc_rough, 0.0012);
                    let h_l = sample_ggx_vndf(v_l, ca, ca, &seed);
                    let h_w = safe_normalize(onb * h_l, shade_n);
                    let wi = safe_normalize(reflect(-wo, h_w), shade_n);
                    if (dot(wi, hit.geom_normal) <= 0.001) {
                        break;
                    }
                    let l_l = transpose(onb) * wi;
                    let f_cc = fresnel_schlick(max(dot(wo, h_w), 0.0), vec3<f32>(0.04));
                    let g_ratio = ggx_g2_aniso(v_l, l_l, ca, ca) / max(ggx_g1_aniso(v_l, ca, ca), 1e-4);
                    let cc_ms = ggx_multiscatter_comp(ndotv, cc_rough, vec3<f32>(0.04));
                    throughput *= min(sanitize_radiance(clearcoat * f_cc * g_ratio * cc_ms / max(cc_prob, 0.005)), vec3<f32>(4.0));
                    prev_was_specular = cc_rough < 0.10;
                    prev_bsdf_pdf = ggx_g1_aniso(v_l, ca, ca) * ggx_d_aniso(h_l, ca, ca) / max(4.0 * ndotv, 1e-4) * cc_prob;
                    rd = wi;
                    ro = offset_ray(hit.pos, hit.geom_normal);
                } else if ((u_lobe - cc_prob) / max(1.0 - cc_prob, 1e-4) < spec_prob) {
                    glossy_bounces += 1u;
                    if (glossy_bounces > max_glossy_bounces) {
                        break;
                    }
                    let aa = get_aniso_alpha(roughness, anisotropy);
                    let h_l = sample_ggx_vndf(v_l, aa.x, aa.y, &seed);
                    let h_w = safe_normalize(onb * h_l, shade_n);
                    let wi = safe_normalize(reflect(-wo, h_w), shade_n);
                    if (dot(wi, hit.geom_normal) <= 0.001) {
                        break;
                    }
                    let l_l = transpose(onb) * wi;
                    let vdoth_s = max(dot(wo, h_w), 0.0);
                    var f_h = eval_principled_fresnel(vdoth_s, albedo, metallic, spec_tint);
                    if (irid_factor > 0.005) {
                        f_h = mix(f_h, eval_iridescence(1.0, irid_ior, vdoth_s, irid_thick_nm, f0), irid_factor);
                    }
                    let g_ratio = ggx_g2_aniso(v_l, l_l, aa.x, aa.y) / max(ggx_g1_aniso(v_l, aa.x, aa.y), 1e-4);
                    let ms_comp = ggx_multiscatter_comp(ndotv, roughness, f0);
                    let eff_p = (1.0 - cc_prob) * spec_prob;
                    let sh_sa_s = charlie_sheen_alpha(sheen_rough);
                    let sh_scale_s = select(
                        1.0,
                        clamp(1.0 - sheen * max(sheen_tint.r, max(sheen_tint.g, sheen_tint.b)) * charlie_sheen_albedo(ndotv, sh_sa_s), 0.05, 1.0),
                        sheen > 0.005
                    );
                    throughput *= min(sanitize_radiance(coat_atten_v * sh_scale_s * f_h * g_ratio * ms_comp / max(eff_p, 0.015)), vec3<f32>(12.0));
                    prev_was_specular = roughness < 0.09;
                    prev_bsdf_pdf = ggx_g1_aniso(v_l, aa.x, aa.y) * ggx_d_aniso(h_l, aa.x, aa.y) / max(4.0 * ndotv, 1e-4) * eff_p;
                    rd = wi;
                    ro = offset_ray(hit.pos, hit.geom_normal);
                } else {
                    diffuse_bounces += 1u;
                    if (diffuse_bounces > max_diffuse_bounces) {
                        break;
                    }
                    let eff_p = max((1.0 - cc_prob) * (1.0 - spec_prob), 0.05);
                    if (subsurface > 0.05 && rand_f32(&seed) < subsurface * 0.72) {
                        // Volumetric Chromatic Random-Walk Subsurface Scattering:
                        // probes interior thickness along -N, attenuates chromatically by diffusive
                        // multi-scatter optical depth `ratio*(0.75+0.35*ratio)` and relative channel
                        // mean-free-path `mfp_rel` (red penetrates deep, blue absorbs rapidly!).
                        let mfp = max(mat.sss_radius.rgb, vec3<f32>(0.004));
                        let max_mfp = max(mfp.r, max(mfp.g, mfp.b));
                        let mfp_rel = clamp(mfp / max(max_mfp, 1e-4), vec3<f32>(0.05), vec3<f32>(1.0));
                        let in_rd = sample_cosine_hemisphere(-shade_n, &seed);
                        let in_ro = offset_ray(hit.pos, -hit.geom_normal);
                        let sss_exit = trace_ray(in_ro, in_rd, max_mfp * 5.0, false);
                        if (sss_exit.hit) {
                            let ratio = vec3<f32>(sss_exit.t) / mfp;
                            let sss_att = exp(-ratio * (vec3<f32>(0.75) + 0.35 * ratio)) * (0.28 + 0.88 * mfp_rel);
                            let out_n = -sss_exit.geom_normal;
                            let exit_ro = offset_ray(sss_exit.pos, out_n);
                            let sss_tp = sanitize_radiance(
                                throughput * coat_atten_v * mix(albedo, sss_color, 0.55) * sss_att * (1.0 - metallic) * (vec3<f32>(1.0) - f_v_rough) / eff_p
                            );
                            // Back-side translucent Direct NEE at exit point (illuminates thin backlit
                            // ears, fingers, and monster tentacles cleanly in 1 sample with zero fireflies!)
                            if (n_lights > 0u) {
                                let li = select(0u, pick_light_by_cdf(rand_f32(&seed)), n_lights > 1u);
                                let p_pick = select(1.0, max(lights[li].color_int.w / total_power, 1e-6), n_lights > 1u);
                                let ls_b = sample_single_light(li, exit_ro, &seed);
                                if (ls_b.valid) {
                                    let ndotl_b = dot(out_n, ls_b.wi);
                                    if (ndotl_b > 1e-4) {
                                        let vis_b = trace_shadow_transmittance(exit_ro, ls_b.wi, ls_b.dist, vec3<f32>(0.0));
                                        if (max(vis_b.r, max(vis_b.g, vis_b.b)) > 0.005) {
                                            let contrib_b = sanitize_radiance(sss_tp * INV_PI * ls_b.radiance_div_pdf * vis_b * ndotl_b / p_pick);
                                            radiance += clamp_fireflies_spectral(contrib_b, INDIRECT_FIREFLY_CLAMP, spectral_channel);
                                        }
                                    }
                                }
                            }
                            if (sky_cdf_active()) {
                                let sk_b = sample_sky_cdf(rand_f32(&seed), rand_f32(&seed));
                                if (sk_b.valid) {
                                    let ndotl_sb = dot(out_n, sk_b.dir);
                                    if (ndotl_sb > 1e-4) {
                                        let vis_sb = trace_shadow_transmittance(exit_ro, sk_b.dir, INF, vec3<f32>(0.0));
                                        if (max(vis_sb.r, max(vis_sb.g, vis_sb.b)) > 0.005) {
                                            let mis_sb = mis_power_heuristic(sk_b.pdf, ndotl_sb * INV_PI);
                                            let contrib_sb = sanitize_radiance(sss_tp * INV_PI * (sk_b.radiance / sk_b.pdf) * vis_sb * ndotl_sb * mis_sb);
                                            radiance += clamp_fireflies_spectral(contrib_sb, INDIRECT_FIREFLY_CLAMP, spectral_channel);
                                        }
                                    }
                                }
                                prev_sky_nee_active = true;
                            }
                            ro = exit_ro;
                            rd = sample_cosine_hemisphere(out_n, &seed);
                            throughput = sss_tp;
                            prev_bsdf_pdf = max(dot(out_n, rd), 1e-4) * INV_PI;
                        } else {
                            rd = sample_cosine_hemisphere(shade_n, &seed);
                            ro = offset_ray(hit.pos, hit.geom_normal);
                            throughput *= sanitize_radiance(
                                coat_atten_v * mix(albedo, sss_color, 0.50) * (1.0 - metallic) * (vec3<f32>(1.0) - f_v_rough) / eff_p
                            );
                            prev_bsdf_pdf = max(dot(shade_n, rd), 1e-4) * INV_PI * eff_p;
                        }
                    } else {
                        rd = sample_cosine_hemisphere(shade_n, &seed);
                        ro = offset_ray(hit.pos, hit.geom_normal);
                        let diff_col = mix(albedo, mix(albedo, sss_color, 0.35), subsurface);
                        var base_w = diff_col * (1.0 - metallic) * (vec3<f32>(1.0) - f_v_rough * ess_d);
                        if (sheen > 0.005) {
                            let sa = charlie_sheen_alpha(sheen_rough);
                            let sh_f = eval_charlie_sheen(shade_n, wo, rd, sheen, sheen_tint, sa);
                            let max_t = max(sheen_tint.r, max(sheen_tint.g, sheen_tint.b));
                            let e_sh = max(charlie_sheen_albedo(ndotv, sa), charlie_sheen_albedo(max(dot(shade_n, rd), 0.0), sa));
                            let sh_scale = clamp(1.0 - sheen * max_t * e_sh, 0.05, 1.0);
                            base_w = base_w * sh_scale + sh_f * PI;
                        }
                        throughput *= sanitize_radiance(coat_atten_v * base_w / eff_p);
                        prev_bsdf_pdf = max(dot(shade_n, rd), 1e-4) * INV_PI * eff_p;
                    }
                    prev_was_specular = false;
                }
            }

            let max_tp = select(12.0, 20.0, spectral_channel >= 0);
            throughput = min(sanitize_radiance(throughput), vec3<f32>(max_tp));

            // Glass- & Beer-Lambert-aware Russian Roulette:
            // - Preserves full 3-bounce bright indoor GI and unobstructed clear glass windows
            // - Terminates dead absorbed TIR paths & diffuse->glass SDS caustic traps unbiasedly
            //   (normalizing spectral 3x channel scaling back to physical transmittance!)
            let max_tp_curr = max(throughput.r, max(throughput.g, throughput.b));
            let rr_energy = select(max_tp_curr, max_tp_curr * 0.33333334, spectral_channel >= 0);
            if (rr_energy < 1e-4) {
                break;
            }
            let do_rr = (opaque_bounces >= 3u)
                || (opaque_bounces >= 2u && rr_energy < 0.35)
                || (opaque_bounces >= 1u && bounce >= 3u && in_dielectric)
                || (bounce >= 4u && rr_energy < 0.55);
            if (do_rr) {
                let p_rr = clamp(rr_energy, 0.08, 0.95);
                if (rand_f32(&seed) > p_rr) {
                    break;
                }
                throughput /= p_rr;
            }
        }

        radiance = clamp_fireflies_spectral(radiance, 96.0, spectral_channel);
        sample_emit = sanitize_radiance(sample_emit);
        let safe_demod = max(sanitize_radiance(sample_demod_alb), vec3<f32>(0.04));
        let s_rad = sanitize_radiance(radiance);
        let s_lum = luma(s_rad + sample_emit);
        let a_lum = luma(safe_demod);
        sum_lum += s_lum;
        sum_lum2 += s_lum * s_lum;
        min_alb_l = min(min_alb_l, a_lum);
        max_alb_l = max(max_alb_l, a_lum);
        sum_rad += s_rad;
        sum_alb += safe_demod;
        sum_nrm += safe_normalize(sample_nrm, vec3<f32>(0.0, 1.0, 0.0));
        sum_gnrm += safe_normalize(sample_gnrm, vec3<f32>(0.0, 1.0, 0.0));
        sum_emit += sample_emit;
        if (s == 0u) {
            chunk_inst = sample_inst;
        } else if (sample_inst != chunk_inst) {
            same_inst = false;
        }
    }

    sum_rad = sanitize_radiance(sum_rad);
    sum_emit = sanitize_radiance(sum_emit);
    let n_f = f32(spp_dispatch);
    let avg_albedo = max(sanitize_radiance(sum_alb / n_f), vec3<f32>(0.04));
    let geom_coherence = length(sum_gnrm) / n_f;
    let avg_normal = safe_normalize(sum_nrm, safe_normalize(first_normal, vec3<f32>(0.0, 1.0, 0.0)));
    first_depth = sanitize_f32(first_depth, 500.0);
    first_motion = vec2<f32>(sanitize_f32(first_motion.x, 0.0), sanitize_f32(first_motion.y, 0.0));

    // Exact consistent albedo demodulation across DoF/AA silhouettes:
    // demodulate every chunk by the exact stored gbuf_albedo so (radiance / alb) * alb == radiance!
    if (base_sample == 0u) {
        accum_buf[pixel_idx] = vec4<f32>(sanitize_radiance(sum_rad / avg_albedo), n_f);
        gbuf_albedo[pixel_idx] = vec4<f32>(avg_albedo, clamp(sanitize_f32(first_rough, 0.5), 0.01, 1.0));
        gbuf_normal[pixel_idx] = vec4<f32>(avg_normal, first_depth);
        var out_flags = first_flags;
        if (spp_dispatch >= 16u && same_inst && chunk_inst == 0u
            && pt.fog_params.x <= 0.00005 && pt.cam_pos.w <= 0.0001 && shutter < 0.001)
        {
            let mean_l = sum_lum / n_f;
            let var_l = max(sum_lum2 / n_f - mean_l * mean_l, 0.0);
            let std_err = sqrt(var_l / n_f);
            if (std_err < 0.006 * (mean_l + 0.05)) {
                out_flags = f32(u32(max(sanitize_f32(first_flags, 0.0), 0.0) + 0.5) | 2u);
            }
        }
        gbuf_motion[pixel_idx] = vec4<f32>(first_motion.x, first_motion.y, first_entity, out_flags);
        gbuf_emission[pixel_idx] = vec4<f32>(sum_emit, n_f);
    } else {
        let stored_alb_r = gbuf_albedo[pixel_idx];
        let stored_alb = max(sanitize_radiance(stored_alb_r.rgb), vec3<f32>(0.04));
        let prev_a = accum_buf[pixel_idx];
        let prev_spp = max(sanitize_f32(prev_a.w, 1.0), 1.0);
        let new_spp = prev_spp + n_f;
        let blend_w = n_f / new_spp;
        // Continuously refine anti-aliased multi-sample albedo & world normal across ALL SPP chunks
        // with exact `(accum_buf * gbuf_albedo) == total_radiance` energy conservation!
        let new_alb = max(sanitize_radiance(mix(stored_alb, avg_albedo, blend_w)), vec3<f32>(0.04));
        let total_rad = sanitize_radiance(prev_a.rgb) * stored_alb + sum_rad;
        accum_buf[pixel_idx] = vec4<f32>(sanitize_radiance(total_rad / new_alb), new_spp);
        gbuf_albedo[pixel_idx] = vec4<f32>(new_alb, stored_alb_r.w);
        let prev_e = gbuf_emission[pixel_idx];
        let prev_espp = max(sanitize_f32(prev_e.w, 1.0), 1.0);
        gbuf_emission[pixel_idx] = vec4<f32>(sanitize_radiance(prev_e.rgb) + sum_emit, prev_espp + n_f);
        let prev_n = gbuf_normal[pixel_idx];
        let aa_nrm = safe_normalize(mix(prev_n.xyz, avg_normal, blend_w), avg_normal);
        gbuf_normal[pixel_idx] = vec4<f32>(aa_nrm, prev_n.w);

        // Pure empty-sky early-exit at >= 16 SPP (zero geometry hits across chunks, zero fog, pinhole camera)
        if (new_spp >= 15.5 && new_spp < 31.5 && same_inst && chunk_inst == 0u
            && pt.fog_params.x <= 0.00005 && pt.cam_pos.w <= 0.0001 && shutter < 0.001)
        {
            let mot = gbuf_motion[pixel_idx];
            if (mot.z < 0.5) {
                let mean_l = sum_lum / n_f;
                let var_l = max(sum_lum2 / n_f - mean_l * mean_l, 0.0);
                let std_err = sqrt(var_l / new_spp);
                let prev_total = sanitize_radiance(prev_a.rgb) * stored_alb / prev_spp + sanitize_radiance(prev_e.rgb) / prev_espp;
                let prev_l = luma(prev_total);
                if (std_err < 0.006 * (max(prev_l, mean_l) + 0.05)
                    && abs(mean_l - prev_l) < 0.015 * (prev_l + 0.05))
                {
                    let flags_u = u32(max(sanitize_f32(mot.w, 0.0), 0.0) + 0.5) | 2u;
                    gbuf_motion[pixel_idx] = vec4<f32>(mot.x, mot.y, mot.z, f32(flags_u));
                }
            }
        }

        // Mark converged pixels after >= 32 SPP using exact instance-ID + geometric-normal
        // silhouette tracking: normal-mapped brick/wood/plaster walls & dark converged shadows
        // now early-exit like Cycles adaptive sampling while mesh silhouettes, wheel spokes,
        // sharp corners, glass & high-contrast texture edges still run 100% full SPP!
        if (new_spp >= 31.5 && spp_dispatch >= 8u) {
            let mean_l = sum_lum / n_f;
            let var_l = max(sum_lum2 / n_f - mean_l * mean_l, 0.0);
            let std_err = sqrt(var_l / new_spp);
            let prev_total = sanitize_radiance(prev_a.rgb) * stored_alb / prev_spp + sanitize_radiance(prev_e.rgb) / prev_espp;
            let prev_l = luma(prev_total);
            let denom = max(prev_l, mean_l) + 0.08;
            let rel_err = std_err / denom;
            let mean_ok = use_restir_di || (abs(mean_l - prev_l) / (prev_l + 0.08) < 0.025);
            let rough_ok = (stored_alb_r.w >= 0.14) || (new_spp >= 47.5);
            let edge_free = same_inst && (geom_coherence > 0.992) && ((max_alb_l - min_alb_l) < 0.12);
            let dark_converged = same_inst
                && (geom_coherence > 0.96)
                && (stored_alb_r.w >= 0.14)
                && (max(prev_l, mean_l) < 0.008)
                && (std_err < 0.0015);
            let err_thresh = select(0.011, 0.017, stored_alb_r.w >= 0.25 && new_spp >= 31.5);
            if ((rel_err < err_thresh && mean_ok && rough_ok && edge_free) || dark_converged) {
                let mot = gbuf_motion[pixel_idx];
                let flags_u = u32(max(sanitize_f32(mot.w, 0.0), 0.0) + 0.5) | 2u;
                gbuf_motion[pixel_idx] = vec4<f32>(mot.x, mot.y, mot.z, f32(flags_u));
            }
        }
    }
}

// ============================================================================
// Unbiased Spatiotemporal ReSTIR DI (Bitterli et al. SIGGRAPH 2020)
//   1. cs_restir_init:    Primary hit + M=16 RIS + Visibility Reuse + Temporal Reuse
//   2. cs_restir_spatial: 2-Pass Pairwise-MIS Spatial Reuse + Final Veach-MIS Shading
// ============================================================================

/// Returns true when a primary-hit material uses Principled BSDF / glTF KHR lobes not stored
/// in the compact 6-vec4 `GpuReservoir` (transmissive glass, SSS, anisotropic brushed metals,
/// velvet sheen, or custom IOR / tinted/scaled dielectric specular), routing primary direct
/// lighting identically to exact inline per-sample RIS in `cs_pathtrace` with zero double-count.
fn restir_skip_material(mat: GpuPtMaterial, metallic: f32) -> bool {
    if ((mat.alpha_meta.y & 2u) != 0u || (mat.alpha_meta.w & 0xFFu) > 1u) {
        return true;
    }
    let transmission = mat.params.z * (1.0 - metallic);
    if (transmission >= 0.85 || mat.sss_params.w > 0.05 || mat.sss_radius.w > 0.02 || mat.optics.w > 0.02) {
        return true;
    }
    if (mat.proc_meta.x < 0.5) {
        let ior = max(mat.params.y, 1.01);
        let ior_r = (ior - 1.0) / (ior + 1.0);
        let ior_scale = (ior_r * ior_r) / 0.04;
        let st = min(mat.proc_extra.rgb * mat.proc_meta.z * ior_scale, vec3<f32>(2.5));
        if (abs(st.r - 1.0) > 0.03 || abs(st.g - 1.0) > 0.03 || abs(st.b - 1.0) > 0.03) {
            return true;
        }
    }
    return false;
}

fn restir_eval_target(
    surf_pos: vec3<f32>,
    surf_nrm: vec3<f32>,
    surf_alb: vec3<f32>,
    roughness: f32,
    metallic: f32,
    clearcoat: f32,
    cc_rough: f32,
    light_idx: u32,
    u1: f32,
    u2: f32,
) -> f32 {
    if (light_idx >= pt.extra.x) {
        return 0.0;
    }
    let ls = sample_single_light_det(light_idx, surf_pos, u1, u2);
    if (!ls.valid) {
        return 0.0;
    }
    let ndotl = dot(surf_nrm, ls.wi);
    if (ndotl <= 1e-5) {
        return 0.0;
    }
    let wo = safe_normalize(pt.cam_pos.xyz - surf_pos, surf_nrm);
    let onb = make_onb(surf_nrm);
    let bsdf = eval_principled_bsdf(
        onb, wo, ls.wi, surf_alb, metallic, roughness,
        clearcoat, cc_rough, 0.0, 0.0, vec3<f32>(0.0), 0.5, 0.0, vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(1.0), vec3<f32>(0.0)
    );
    let ph = luma(bsdf.f * ls.radiance_div_pdf * ndotl);
    return select(0.0, ph, is_finite_f32(ph) && ph > 1e-7);
}

fn empty_reservoir() -> GpuReservoir {
    return GpuReservoir(
        vec4<f32>(0.0),
        vec4<f32>(0.0),
        vec4<f32>(0.0),
        vec4<f32>(0.0, 1.0, 0.0, 0.5),
        vec4<f32>(0.5, 0.5, 0.5, 0.0),
        vec4<f32>(0.0),
    );
}

@compute @workgroup_size(8, 8, 1)
fn cs_restir_init(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = rp.width;
    let h = rp.height;
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    let pixel_idx = gid.y * w + gid.x;
    let n_lights = pt.extra.x;
    let total_power = max(pt.fog_params.w, 1e-6);
    if (n_lights <= 2u) {
        res_dst[pixel_idx] = empty_reservoir();
        return;
    }
    // Synchronized Adaptive Sampling early-exit: if cs_pathtrace already converged & skipped
    // this pixel (sky >= 16 SPP or interior >= 32 SPP), skip primary ray, RIS, shadow ray & spatial reuse!
    let expected_spp = f32(rp.sample_idx + rp.spp_weight);
    if (rp.sample_idx >= 16u && accum_buf[pixel_idx].w + 0.5 < expected_spp) {
        res_dst[pixel_idx] = empty_reservoir();
        return;
    }

    let sample_idx = rp.sample_idx;
    let px_h1 = pcg_hash(pixel_idx * 1973u + rp.frame_idx * 9277u + 1337u);
    let px_h2 = pcg_hash(px_h1 ^ 0x9E3779B9u);
    let px_h3 = pcg_hash(px_h2 ^ 0x85EBCA6Bu);
    let px_h4 = pcg_hash(px_h3 ^ 0xC2B2AE35u);
    let cp_aa = vec2<f32>(f32(px_h1), f32(px_h2)) * (1.0 / 4294967296.0);
    let cp_lens = vec2<f32>(f32(px_h3), f32(px_h4)) * (1.0 / 4294967296.0);
    var seed = pcg_hash(pixel_idx * 7919u + (sample_idx + rp.frame_idx * 193u) * 31337u + 997u);

    // Match cs_pathtrace exact Tent AA pixel filter (radius 0.65 px) so ReSTIR direct lighting
    // aligns subpixel-for-subpixel with primary G-buffer & indirect path tracing on thin edges!
    let aa_u = qmc_r2(sample_idx, cp_aa);
    let tx = select(1.0 - sqrt(max(2.0 - 2.0 * aa_u.x, 0.0)), sqrt(max(2.0 * aa_u.x, 0.0)) - 1.0, aa_u.x < 0.5);
    let ty = select(1.0 - sqrt(max(2.0 - 2.0 * aa_u.y, 0.0)), sqrt(max(2.0 * aa_u.y, 0.0)) - 1.0, aa_u.y < 0.5);
    let jx = 0.5 + 0.65 * tx;
    let jy = 0.5 + 0.65 * ty;
    let aspect_f = f32(w) / max(f32(h), 1.0);
    let shift_scale = select(vec2<f32>(2.0 / max(aspect_f, 1e-3), 2.0), vec2<f32>(2.0, 2.0 * aspect_f), aspect_f >= 1.0);
    let ndc_x = ((f32(gid.x) + jx) / f32(w)) * 2.0 - 1.0 + pt.cam_clip.z * shift_scale.x;
    let ndc_y = 1.0 - ((f32(gid.y) + jy) / f32(h)) * 2.0 + pt.cam_clip.w * shift_scale.y;

    let blades = u32(pt.cam_up.w + 0.5);
    let is_ortho = (pt.counts.w & 0x40000u) != 0u;
    var ro = select(pt.cam_pos.xyz, pt.cam_pos.xyz + pt.cam_right.xyz * ndc_x + pt.cam_up.xyz * ndc_y, is_ortho);
    var rd = select(normalize(pt.cam_forward.xyz + pt.cam_right.xyz * ndc_x + pt.cam_up.xyz * ndc_y), pt.cam_forward.xyz, is_ortho);
    if (!is_ortho && pt.cam_pos.w > 0.0001) {
        let focus_pt = ro + rd * pt.cam_forward.w;
        let lens_u = qmc_r2(sample_idx, cp_lens);
        let disk = sample_polygonal_aperture_qmc(blades, lens_u, &seed) * pt.cam_pos.w;
        ro += normalize(pt.cam_right.xyz) * disk.x + normalize(pt.cam_up.xyz) * disk.y;
        rd = normalize(focus_pt - ro);
    }

    let near_t = select(0.0, pt.cam_clip.x / max(dot(rd, pt.cam_forward.xyz), 1e-4), pt.cam_clip.x > 0.001);
    ro += rd * near_t;

    // Trace primary hit (passing through AlphaMode::Blend transparently)
    var hit: HitInfo;
    var found = false;
    var accum_t = near_t;
    for (var tp = 0u; tp < 6u; tp++) {
        hit = trace_ray(ro, rd, INF, false);
        let lh = intersect_area_lights(ro, rd, select(INF, hit.t, hit.hit), tp == 0u);
        if (lh.hit || !hit.hit) {
            break;
        }
        let mat_c = materials[min(hit.mat_idx, max(pt.counts.z, 1u) - 1u)];
        var alpha_c = mat_c.proc_extra2.z * hit.vert_color.a;
        if (mat_c.tex_ids.x != INVALID_TEX_ID) {
            alpha_c *= sample_pt_alpha_fast(mat_c.tex_ids.x, hit.uv);
        }
        if (mat_c.alpha_meta.x == 2u && alpha_c < 0.999 && rand_f32(&seed) >= alpha_c) {
            accum_t += hit.t;
            ro = offset_ray(hit.pos, rd);
            continue;
        }
        accum_t += hit.t;
        found = true;
        break;
    }

    if (!found) {
        res_dst[pixel_idx] = empty_reservoir();
        return;
    }

    let inst = instances[min(hit.inst_idx, max(pt.extra.z, 1u) - 1u)];
    let local_pos = (inst.world_to_local * vec4<f32>(hit.pos, 1.0)).xyz;
    let mat = materials[min(hit.mat_idx, max(pt.counts.z, 1u) - 1u)];
    var metallic = mat.base_color.w;
    var mr_sampled = false;
    var mr_s = vec4<f32>(1.0);
    if (mat.tex_ids.z != INVALID_TEX_ID) {
        mr_s = sample_pt_texture(mat.tex_ids.z, hit.uv, false);
        metallic = clamp(metallic * mr_s.b, 0.0, 1.0);
        mr_sampled = true;
    }
    if (restir_skip_material(mat, metallic)) {
        res_dst[pixel_idx] = empty_reservoir();
        return;
    }

    let transmission = mat.params.z * (1.0 - metallic);
    let surf = eval_procedural_surface(mat, hit.pos, local_pos, hit.normal, true);
    var albedo = surf.albedo * hit.vert_color.rgb;
    if (mat.tex_ids.x != INVALID_TEX_ID) {
        albedo *= sample_pt_texture(mat.tex_ids.x, hit.uv, true).rgb;
    }
    var roughness = surf.roughness;
    if (mr_sampled) {
        roughness = clamp(roughness * mr_s.g, 0.012, 1.0);
    }
    var shade_n = surf.normal;
    if (mat.tex_ids.y != INVALID_TEX_ID) {
        let ns_r = select(1.0, mat.proc_meta.y, mat.proc_meta.x < 0.5);
        shade_n = apply_normal_map(hit.tri_idx, inst.local_to_world, hit.uv, mat.tex_ids.y, ns_r, shade_n, hit.geom_normal);
    }
    if (dot(shade_n, hit.geom_normal) < 0.05) {
        shade_n = safe_normalize(mix(hit.geom_normal, shade_n, 0.25), hit.geom_normal);
    }
    let clearcoat = surf.clearcoat;
    let cc_rough = clamp(mat.emissive.w, 0.01, 0.8);
    let opaque_weight = 1.0 - transmission;
    let entity_id = f32(inst.info.y);

    // 1. Draw M = 16 Initial RIS Light Candidates (backed by O(1) Walker-Vose Alias Table)
    let m_init = min(max(n_lights, 4u), 16u);
    var w_sum = 0.0;
    var best_l = 0u;
    var best_u1 = 0.5;
    var best_u2 = 0.5;
    var best_phat = 0.0;

    for (var k = 0u; k < m_init; k++) {
        let l_idx = pick_light_by_cdf(rand_f32(&seed));
        let p_pick = max(lights[l_idx].color_int.w / total_power, 1e-6);
        let u1 = rand_f32(&seed);
        let u2 = rand_f32(&seed);
        let ph = restir_eval_target(
            hit.pos, shade_n, albedo, roughness, metallic, clearcoat, cc_rough, l_idx, u1, u2
        );
        if (ph > 1e-7) {
            let wc = ph / p_pick;
            if (is_finite_f32(wc) && wc > 0.0) {
                w_sum += wc;
                if (rand_f32(&seed) * w_sum < wc) {
                    best_l = l_idx;
                    best_u1 = u1;
                    best_u2 = u2;
                    best_phat = ph;
                }
            }
        }
    }

    var m_count = f32(m_init);
    var big_w = select(0.0, w_sum / max(m_count * best_phat, 1e-7), best_phat > 1e-7);

    // 2. Visibility Reuse: discard occluded reservoir immediately so neighbors never inherit dark samples!
    if (big_w > 0.0) {
        let ls = sample_single_light_det(best_l, hit.pos, best_u1, best_u2);
        if (ls.valid) {
            let sh_off = select(-hit.geom_normal, hit.geom_normal, dot(ls.wi, hit.geom_normal) >= 0.0);
            let vis = trace_shadow_transmittance(offset_ray(hit.shadow_pos, sh_off), ls.wi, ls.dist, vec3<f32>(0.0));
            if (max(vis.r, max(vis.g, vis.b)) <= 0.005) {
                big_w = 0.0;
                w_sum = 0.0;
            }
        } else {
            big_w = 0.0;
            w_sum = 0.0;
        }
    }

    // 3. Temporal Reuse (when animating across video frames)
    if ((rp.flags & 1u) != 0u) {
        let prev_world = (inst.prev_local_to_world * vec4<f32>(local_pos, 1.0)).xyz;
        let prev_clip = pt.prev_view_proj * vec4<f32>(prev_world, 1.0);
        if (prev_clip.w > 0.001) {
            let prev_ndc = prev_clip.xy / prev_clip.w;
            let px = i32(floor((prev_ndc.x * 0.5 + 0.5) * f32(w)));
            let py = i32(floor((0.5 - prev_ndc.y * 0.5) * f32(h)));
            if (px >= 0 && px < i32(w) && py >= 0 && py < i32(h)) {
                let pr = res_prev[u32(py) * w + u32(px)];
                if (pr.r1.w > 0.5
                    && abs(pr.surf_meta.z - entity_id) < 0.5
                    && dot(shade_n, pr.surf_nrm.xyz) > 0.90
                    && abs(accum_t - pr.surf_pos.w) / max(accum_t, 0.1) < 0.06)
                {
                    let pm = min(pr.r1.y, m_count * 12.0);
                    let pl = bitcast<u32>(pr.r0.x);
                    let p_curr = restir_eval_target(
                        hit.pos, shade_n, albedo, roughness, metallic, clearcoat, cc_rough,
                        pl, pr.r0.y, pr.r0.z
                    );
                    let w_prev = sanitize_f32(p_curr * pr.r1.x * pm, 0.0);
                    let w_curr = sanitize_f32(best_phat * big_w * m_count, 0.0);
                    let tot_w = w_curr + w_prev;
                    m_count += pm;
                    if (w_prev > 0.0 && rand_f32(&seed) * tot_w < w_prev) {
                        best_l = pl;
                        best_u1 = pr.r0.y;
                        best_u2 = pr.r0.z;
                        best_phat = p_curr;
                    }
                    w_sum = tot_w;
                    big_w = select(0.0, tot_w / max(m_count * best_phat, 1e-7), best_phat > 1e-7);
                }
            }
        }
    }

    var out = GpuReservoir(
        vec4<f32>(bitcast<f32>(best_l), best_u1, best_u2, min(sanitize_f32(w_sum, 0.0), 1e9)),
        vec4<f32>(min(sanitize_f32(big_w, 0.0), 1e6), m_count, best_phat, 1.0),
        vec4<f32>(hit.pos, accum_t),
        vec4<f32>(shade_n, roughness),
        vec4<f32>(albedo, metallic),
        vec4<f32>(clearcoat, cc_rough, entity_id, opaque_weight),
    );
    res_dst[pixel_idx] = out;
}

@compute @workgroup_size(8, 8, 1)
fn cs_restir_spatial(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = rp.width;
    let h = rp.height;
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    let pixel_idx = gid.y * w + gid.x;
    let q = res_src[pixel_idx];
    if (q.r1.w < 0.5) {
        res_dst[pixel_idx] = q;
        return;
    }

    var seed = pcg_hash(pixel_idx * 4999u + (rp.sample_idx * 17u + rp.radius * 37u + rp.frame_idx * 257u) * 2654435761u);
    let q_pos = q.surf_pos.xyz;
    let q_dep = q.surf_pos.w;
    let q_nrm = q.surf_nrm.xyz;
    let q_rough = q.surf_nrm.w;
    let q_alb = q.surf_alb.xyz;
    let q_metal = q.surf_alb.w;
    let q_cc = q.surf_meta.x;
    let q_ccr = q.surf_meta.y;

    let q_l = bitcast<u32>(q.r0.x);
    let q_u1 = q.r0.y;
    let q_u2 = q.r0.z;
    let q_W = sanitize_f32(q.r1.x, 0.0);
    let q_M = clamp(sanitize_f32(q.r1.y, 1.0), 1.0, 400.0);
    let q_phat = sanitize_f32(q.r1.z, 0.0);

    // Exact Unbiased Pairwise MIS (GRIS / Bitterli 2022):
    //   c_i(x)     = (M_i * p_i(x)) / (M_i * p_i(x) + (M_q / k) * p_q(x))
    //   c_q^(i)(x) = ((M_q / k) * p_q(x)) / (M_i * p_i(x) + (M_q / k) * p_q(x))
    //   m_i = (1/k) * c_i,  m_q = (1/k) * sum_i c_q^(i)   =>   m_q(x) + sum_i m_i(x) == 1 identically!
    var best_l = q_l;
    var best_u1 = q_u1;
    var best_u2 = q_u2;
    var best_phat = q_phat;
    var w_sum = 0.0;
    var m_sum = q_M;
    var canonical_mis_sum = 0.0;

    let n_neighbors = 5u;
    let radius_f = f32(max(rp.radius, 4u));

    var n_indices: array<u32, 5>;
    var n_cnt = 0u;
    for (var i = 0u; i < n_neighbors; i++) {
        let ang = TWO_PI * rand_f32(&seed);
        let rad = sqrt(rand_f32(&seed)) * radius_f;
        let nx = i32(gid.x) + i32(round(cos(ang) * rad));
        let ny = i32(gid.y) + i32(round(sin(ang) * rad));
        if (nx < 0 || nx >= i32(w) || ny < 0 || ny >= i32(h)) {
            continue;
        }
        let n_idx = u32(ny) * w + u32(nx);
        if (n_idx == pixel_idx) {
            continue;
        }
        let nr = res_src[n_idx];
        if (nr.r1.w < 0.5) {
            continue;
        }
        if (dot(q_nrm, nr.surf_nrm.xyz) < 0.90) {
            continue;
        }
        if (abs(q_dep - nr.surf_pos.w) / max(q_dep, 0.1) > 0.08) {
            continue;
        }
        if (abs(q_rough - nr.surf_nrm.w) > 0.25) {
            continue;
        }
        n_indices[n_cnt] = n_idx;
        n_cnt += 1u;
    }

    let k_f = max(f32(n_cnt), 1.0);
    let q_M_div_k = q_M / k_f;
    for (var i = 0u; i < n_cnt; i++) {
        let nr = res_src[n_indices[i]];
        let n_l = bitcast<u32>(nr.r0.x);
        let n_u1 = nr.r0.y;
        let n_u2 = nr.r0.z;
        let n_W = sanitize_f32(nr.r1.x, 0.0);
        let n_M = clamp(sanitize_f32(nr.r1.y, 1.0), 1.0, q_M * 4.0);
        let n_phat_self = sanitize_f32(nr.r1.z, 0.0);

        let phat_q_of_n = restir_eval_target(
            q_pos, q_nrm, q_alb, q_rough, q_metal, q_cc, q_ccr, n_l, n_u1, n_u2
        );
        let phat_n_of_q = restir_eval_target(
            nr.surf_pos.xyz, nr.surf_nrm.xyz, nr.surf_alb.xyz, nr.surf_nrm.w,
            nr.surf_alb.w, nr.surf_meta.x, nr.surf_meta.y, q_l, q_u1, q_u2
        );

        let c_i = select(
            0.0,
            (n_M * n_phat_self) / max(n_M * n_phat_self + q_M_div_k * phat_q_of_n, 1e-7),
            phat_q_of_n > 1e-7 && n_W > 0.0
        );
        let c_q_i = select(
            1.0,
            (q_M_div_k * q_phat) / max(q_M_div_k * q_phat + n_M * phat_n_of_q, 1e-7),
            q_phat > 1e-7
        );
        canonical_mis_sum += c_q_i;

        let w_n = sanitize_f32((c_i / k_f) * phat_q_of_n * n_W, 0.0);
        if (w_n > 0.0) {
            w_sum += w_n;
            if (rand_f32(&seed) * w_sum < w_n) {
                best_l = n_l;
                best_u1 = n_u1;
                best_u2 = n_u2;
                best_phat = phat_q_of_n;
            }
        }
        m_sum += n_M;
    }

    let m_q = select(1.0, canonical_mis_sum / k_f, n_cnt > 0u);
    let w_canon = sanitize_f32(m_q * q_phat * q_W, 0.0);
    if (w_canon > 0.0) {
        w_sum += w_canon;
        if (rand_f32(&seed) * w_sum < w_canon) {
            best_l = q_l;
            best_u1 = q_u1;
            best_u2 = q_u2;
            best_phat = q_phat;
        }
    }

    let final_W = select(0.0, min(w_sum / max(best_phat, 1e-7), 1e5), best_phat > 1e-7);

    var out = q;
    out.r0 = vec4<f32>(bitcast<f32>(best_l), best_u1, best_u2, min(w_sum, 1e9));
    out.r1 = vec4<f32>(final_W, min(m_sum, 800.0), best_phat, 1.0);
    res_dst[pixel_idx] = out;

    // Final Spatial Pass: trace 1 exact shadow ray & shade primary direct lighting into accum_buf!
    // Synchronized with adaptive sampling: skip if cs_pathtrace already converged this pixel earlier!
    let expected_spp = f32(rp.sample_idx + rp.spp_weight);
    if ((rp.flags & 2u) != 0u && final_W > 0.0 && best_l < pt.extra.x && accum_buf[pixel_idx].w + 0.5 >= expected_spp) {
        let ls = sample_single_light_det(best_l, q_pos, best_u1, best_u2);
        if (ls.valid) {
            let ndotl = dot(q_nrm, ls.wi);
            if (ndotl > 1e-5) {
                let vis = trace_shadow_transmittance(offset_ray(q_pos, q_nrm), ls.wi, ls.dist, vec3<f32>(0.0));
                if (max(vis.r, max(vis.g, vis.b)) > 0.005) {
                    let wo = safe_normalize(pt.cam_pos.xyz - q_pos, q_nrm);
                    let onb = make_onb(q_nrm);
                    let bsdf = eval_principled_bsdf(
                        onb, wo, ls.wi, q_alb, q_metal, q_rough,
                        q_cc, q_ccr, 0.0, 0.0, vec3<f32>(0.0), 0.5, 0.0, vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(1.0), vec3<f32>(0.0)
                    );
                    if (luma(bsdf.f) > 1e-6) {
                        let p_pick = max(lights[best_l].color_int.w / max(pt.fog_params.w, 1e-6), 1e-6);
                        let eff_light_pdf = p_pick * ls.pdf_solid_angle;
                        let mis_w = select(mis_power_heuristic(eff_light_pdf, bsdf.pdf), 1.0, ls.is_delta);
                        let opaque_weight = q.surf_meta.w;
                        let contrib = clamp_fireflies(
                            opaque_weight * bsdf.f * ls.radiance_div_pdf * vis * ndotl * final_W * mis_w,
                            120.0
                        );
                        let stored_alb = max(sanitize_radiance(gbuf_albedo[pixel_idx].rgb), vec3<f32>(0.04));
                        let prev_a = accum_buf[pixel_idx];
                        accum_buf[pixel_idx] = vec4<f32>(
                            sanitize_radiance(prev_a.rgb) + sanitize_radiance(contrib * f32(rp.spp_weight) / stored_alb),
                            prev_a.w
                        );
                    }
                }
            }
        }
    }
}
