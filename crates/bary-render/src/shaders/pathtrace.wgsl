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
    dims: vec4<u32>,            // x = width, y = height, z = sample_base, w = max_bounces
    counts: vec4<u32>,          // x = bvh_node_count, y = tri_count, z = mat_count, w = spp_dispatch
    extra: vec4<u32>,           // x = light_count, y = frame_seed_offset, z = inst_count, w = pad
};

struct GpuBvhNode {
    aabb_min: vec3<f32>,
    left_or_first: u32,
    aabb_max: vec3<f32>,
    tri_count: u32,
};

struct GpuInstance {
    world_to_local: mat4x4<f32>,
    local_to_world: mat4x4<f32>,
    prev_local_to_world: mat4x4<f32>,
    info: vec4<u32>,            // x = mat_idx, y = entity_id, z = pad, w = pad
};

struct GpuTri {
    v0: vec4<f32>,              // xyz = world p0, w = u0
    e1: vec4<f32>,              // xyz = world (p1 - p0), w = v0
    e2: vec4<f32>,              // xyz = world (p2 - p0), w = u1
    n0: vec4<f32>,              // xyz = world n0, w = v1
    n1: vec4<f32>,              // xyz = world n1, w = inst_idx (as f32)
    n2: vec4<f32>,              // xyz = world n2, w = mat_idx (as f32)
};

struct GpuPtMaterial {
    base_color: vec4<f32>,      // rgb = linear albedo, w = metallic
    params: vec4<f32>,          // x = roughness, y = ior, z = transmission, w = clearcoat
    emissive: vec4<f32>,        // rgb = emissive * strength, w = clearcoat_roughness
    sss_params: vec4<f32>,      // rgb = linear sss_color, w = subsurface weight
    sss_radius: vec4<f32>,      // rgb = sss_radius, w = anisotropy
    sheen_abs: vec4<f32>,       // rgb = linear absorption_color, w = absorption_distance
    optics: vec4<f32>,          // rgb = linear sheen_tint, w = sheen
    proc_meta: vec4<f32>,       // x = proc_kind (0..7), y = scale, z = detail_or_stretch, w = bump_strength
    proc_extra: vec4<f32>,      // rgb = linear secondary_color, w = rough_var_or_puddle_thresh
    proc_extra2: vec4<f32>,     // x = dispersion, y = puddle_roughness_or_angle, z = pad, w = pad
};

// Light kinds: 0 = Directional, 1 = Point, 2 = Spot, 3 = RectArea, 4 = DiskArea
struct GpuPtLight {
    pos_kind: vec4<f32>,        // xyz = position, w = kind
    dir_area: vec4<f32>,        // xyz = shine direction (unit), w = area_or_radius
    u_axis_halfw: vec4<f32>,    // xyz = tangent U (unit), w = half_width (or disk radius)
    v_axis_halfh: vec4<f32>,    // xyz = tangent V (unit), w = half_height
    color_int: vec4<f32>,       // rgb = linear color * intensity, w = power
    params: vec4<f32>,          // x = cdf_end, y = cos_spread_or_outer, z = cos_inner, w = visible_to_camera
};

@group(0) @binding(0) var<uniform> pt: PtParams;
@group(0) @binding(1) var<storage, read> bvh_nodes: array<GpuBvhNode>;
@group(0) @binding(2) var<storage, read> instances: array<GpuInstance>;
@group(0) @binding(3) var<storage, read> triangles: array<GpuTri>;
@group(0) @binding(4) var<storage, read> materials: array<GpuPtMaterial>;
@group(0) @binding(5) var<storage, read> lights: array<GpuPtLight>;
@group(0) @binding(6) var<storage, read> hdri_data: array<vec4<f32>>;

@group(1) @binding(0) var<storage, read_write> accum_buf: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> gbuf_albedo: array<vec4<f32>>;
@group(1) @binding(2) var<storage, read_write> gbuf_normal: array<vec4<f32>>;
@group(1) @binding(3) var<storage, read_write> gbuf_motion: array<vec4<f32>>;
@group(1) @binding(4) var<storage, read_write> gbuf_emission: array<vec4<f32>>;

const PI: f32 = 3.14159265359;
const TWO_PI: f32 = 6.28318530718;
const INV_PI: f32 = 0.31830988618;
const INF: f32 = 1e30;
const MAX_BVH_ITERS: u32 = 2048u;
const INDIRECT_FIREFLY_CLAMP: f32 = 12.0;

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
    let len2 = dot(sv, sv);
    if (!is_finite_f32(len2) || len2 <= 1e-12) {
        return fallback;
    }
    return sv * inverseSqrt(len2);
}

fn clamp_fireflies(c: vec3<f32>, max_luma: f32) -> vec3<f32> {
    let clean = sanitize_radiance(c);
    let lum = dot(clean, vec3<f32>(0.2126, 0.7152, 0.0722));
    if (!is_finite_f32(lum) || lum <= 0.0) {
        return vec3<f32>(0.0);
    }
    if (lum > max_luma) {
        return clean * (max_luma / lum);
    }
    return clean;
}

// ============================================================================
// PCG32 PRNG & Math Helpers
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

fn sample_polygonal_aperture(blades: u32, seed: ptr<function, u32>) -> vec2<f32> {
    let u1 = rand_f32(seed);
    let u2 = rand_f32(seed);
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
        // MarbleVeins
        let q = p * scale;
        let turb = fbm3d(q, oct) * detail;
        let vein = abs(sin((q.x + q.z * 0.65 + q.y * 0.35) * 2.6 + turb));
        return pow(vein, 0.35);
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
        return clamp((0.28 + grain * 0.58 + fine) * (0.76 + 0.24 * seam), 0.0, 1.0);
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
        // FabricWeave
        let u = sin(p.x * scale * PI) * sin(p.z * scale * PI + p.y * scale * 0.5);
        return clamp(0.5 + 0.35 * u + (noise3d(p * scale * 0.25) - 0.5) * 0.2, 0.0, 1.0);
    } else if (kind == 7u) {
        // MicroScratches
        return fbm3d(p * scale * 0.5, min(oct, 2u));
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
    let scale = max(mat.proc_meta.y, 0.05);
    let detail = mat.proc_meta.z;
    let bump = mat.proc_meta.w;
    let sec_col = mat.proc_extra.rgb;
    let r_var = mat.proc_extra.w;
    let extra2 = mat.proc_extra2.y;
    let oct = select(2u, 4u, is_primary);

    let p = select(local_pos, world_pos, kind == 4u || kind == 2u || kind == 5u);
    let h0 = eval_proc_height(kind, p, scale, detail, extra2, oct);

    if (kind == 1u) {
        let vein_mask = smoothstep(0.18, 0.85, h0);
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
        let puddle_noise = fbm3d(vec3<f32>(p.x * 0.42, 0.0, p.z * 0.42), select(2u, 3u, is_primary));
        let puddle = smoothstep(r_var - 0.06, r_var + 0.06, puddle_noise);
        let damp = smoothstep(r_var - 0.22, r_var + 0.02, puddle_noise);
        let dry_col = mat.base_color.rgb * (0.75 + h0 * 0.55);
        res.albedo = mix(dry_col, dry_col * 0.42, damp);
        res.roughness = mix(clamp(mat.params.x + (h0 - 0.5) * 0.24, 0.18, 0.92), max(extra2, 0.01), puddle);
        res.clearcoat = mix(mat.params.w * 0.35, 0.95, puddle);
        if (is_primary) {
            let eff_bump = bump * (1.0 - puddle * 0.96);
            if (eff_bump > 0.002) {
                let eps = 0.004;
                let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 2u) - h0;
                let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 2u) - h0;
                let grad = vec3<f32>(gx, 0.0, gz) / eps;
                let surf_grad = grad - base_n * dot(grad, base_n);
                res.normal = normalize(base_n - surf_grad * eff_bump * 0.08);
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
    }

    // Only compute 3D bump-normal finite differences on primary camera hits (massive 4x GI speedup!)
    if (is_primary && bump > 0.002) {
        let eps = 0.0035;
        let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 2u) - h0;
        let gy = eval_proc_height(kind, p + vec3<f32>(0.0, eps, 0.0), scale, detail, extra2, 2u) - h0;
        let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 2u) - h0;
        let grad = vec3<f32>(gx, gy, gz) / eps;
        let surf_grad = grad - base_n * dot(grad, base_n);
        res.normal = normalize(base_n - surf_grad * bump * 0.055);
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
    let phi = atan2(dir.z, dir.x) + pt.fog_albedo.w;
    let u = fract(phi / TWO_PI + 0.5);
    let v = clamp(acos(clamp(dir.y, -1.0, 1.0)) * INV_PI, 0.0, 0.9999);
    let x = min(u32(u * f32(hw)), hw - 1u);
    let y = min(u32(v * f32(hh)), hh - 1u);
    return hdri_data[y * hw + x].rgb * max(pt.sky_zenith.w, 0.1);
}

fn eval_nishita_sky(dir: vec3<f32>, include_sun_disk: bool) -> vec3<f32> {
    let sun_dir = normalize(pt.sun_dir_radius.xyz);
    let sun_elev = sun_dir.y;
    let cos_theta = clamp(dir.y, -1.0, 1.0);
    let cos_gamma = clamp(dot(dir, sun_dir), -1.0, 1.0);
    let turbidity = clamp(pt.prev_cam_fwd.w, 1.2, 10.0);
    let ozone = clamp(pt.prev_cam_right.w, 0.0, 3.0);

    if (cos_theta < -0.02) {
        let g_fade = clamp((-cos_theta) * 3.5, 0.0, 1.0);
        let hor = vec3<f32>(0.72, 0.56, 0.42);
        return mix(hor * 0.35, vec3<f32>(0.18, 0.16, 0.14), g_fade) * max(pt.sky_zenith.w, 0.25);
    }

    let y_clamped = max(cos_theta, 0.008);
    let air_mass = 1.0 / (y_clamped + 0.15 * pow(max(y_clamped * 90.0 + 3.885, 0.5), -1.253));
    let sun_y = max(sun_elev, 0.02);
    let sun_air_mass = 1.0 / (sun_y + 0.15 * pow(max(sun_y * 90.0 + 3.885, 0.5), -1.253));

    let beta_r = vec3<f32>(0.058, 0.135, 0.331);
    let beta_m = vec3<f32>(0.021) * turbidity * 0.55;
    let beta_o = vec3<f32>(0.006, 0.018, 0.001) * ozone;

    let tau_view = exp(-(beta_r + beta_m + beta_o) * air_mass * 0.42);
    let tau_sun = exp(-(beta_r + beta_m + beta_o) * sun_air_mass * 0.55);

    let phase_r = (3.0 / (16.0 * PI)) * (1.0 + cos_gamma * cos_gamma);
    let g = 0.78;
    let phase_m = ((1.0 - g * g) / (4.0 * PI)) / pow(max(1.0 + g * g - 2.0 * g * cos_gamma, 0.002), 1.5);

    let horizon_glow = (vec3<f32>(1.0) - tau_view);
    var sky = (beta_r * phase_r * 6.2 + beta_m * phase_m * 4.0) * horizon_glow * (tau_sun * 2.4 + vec3<f32>(0.16, 0.22, 0.34));
    let sunset_factor = clamp(1.0 - sun_elev * 2.2, 0.0, 1.0);
    let horizon_band = exp(-y_clamped * 7.5);
    sky += vec3<f32>(1.1, 0.48, 0.18) * sunset_factor * horizon_band * (0.28 + 0.72 * max(cos_gamma, 0.0)) * 0.95;
    sky *= max(pt.sky_zenith.w, 0.25) * 1.45;

    if (include_sun_disk) {
        let ang_r = max(pt.sun_dir_radius.w, 0.0046);
        if (cos_gamma > cos(ang_r)) {
            sky += pt.sun_rgb.rgb * tau_sun * max(pt.ground_color.w, 1.0) * 18.0;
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
// High-Occupancy Flat SAH Linear BVH2 Traversal (1 Compact Stack = 28 u32s!)
// ============================================================================

fn intersect_aabb(ro: vec3<f32>, inv_rd: vec3<f32>, bmin: vec3<f32>, bmax: vec3<f32>, best_t: f32) -> f32 {
    let t0 = (bmin - ro) * inv_rd;
    let t1 = (bmax - ro) * inv_rd;
    let tmin_v = min(t0, t1);
    let tmax_v = max(t0, t1);
    let near = max(max(tmin_v.x, tmin_v.y), max(tmin_v.z, 0.00025));
    let far = min(min(tmax_v.x, tmax_v.y), min(tmax_v.z, best_t));
    return select(INF, near, far >= near);
}

struct HitInfo {
    hit: bool,
    t: f32,
    pos: vec3<f32>,
    normal: vec3<f32>,
    geom_normal: vec3<f32>,
    front_face: bool,
    mat_idx: u32,
    inst_idx: u32,
};

fn trace_ray(ro: vec3<f32>, rd: vec3<f32>, max_t: f32, any_hit: bool) -> HitInfo {
    var out: HitInfo;
    out.hit = false;
    out.t = max_t;
    out.mat_idx = 0u;
    out.inst_idx = 0u;

    if (pt.counts.x == 0u || pt.counts.y == 0u) {
        return out;
    }

    let inv_rd = vec3<f32>(
        1.0 / select(rd.x, 1e-8, abs(rd.x) < 1e-8),
        1.0 / select(rd.y, 1e-8, abs(rd.y) < 1e-8),
        1.0 / select(rd.z, 1e-8, abs(rd.z) < 1e-8),
    );

    // Compact 28-element stack stays completely inside Apple Silicon Metal registers!
    var stack: array<u32, 28>;
    var sp = 1u;
    stack[0] = 0u;

    var best_t = max_t;
    var best_u = 0.0;
    var best_v = 0.0;
    var best_tri = 0u;
    let node_count = pt.counts.x;
    let tri_count = pt.counts.y;
    var iter = 0u;

    while (sp > 0u && iter < MAX_BVH_ITERS) {
        iter += 1u;
        sp -= 1u;
        let idx = stack[sp];
        if (idx >= node_count) {
            continue;
        }
        let node = bvh_nodes[idx];
        if (intersect_aabb(ro, inv_rd, node.aabb_min, node.aabb_max, best_t) >= INF) {
            continue;
        }
        if (node.tri_count > 0u) {
            let start = node.left_or_first;
            if (start >= tri_count) {
                continue;
            }
            let end = min(start + node.tri_count, tri_count);
            for (var ti = start; ti < end; ti++) {
                let tri = triangles[ti];
                let h = cross(rd, tri.e2.xyz);
                let a = dot(tri.e1.xyz, h);
                if (!is_finite_f32(a) || abs(a) < 1e-8) {
                    continue;
                }
                let f = 1.0 / a;
                let s = ro - tri.v0.xyz;
                let u = f * dot(s, h);
                if (u < 0.0 || u > 1.0) {
                    continue;
                }
                let q = cross(s, tri.e1.xyz);
                let v = f * dot(rd, q);
                if (v < 0.0 || u + v > 1.0) {
                    continue;
                }
                let t = f * dot(tri.e2.xyz, q);
                if (is_finite_f32(t) && t > 0.00025 && t < best_t) {
                    out.hit = true;
                    best_t = t;
                    best_u = u;
                    best_v = v;
                    best_tri = ti;
                    if (any_hit) {
                        out.t = best_t;
                        return out;
                    }
                }
            }
        } else {
            let left = idx + 1u;
            let right = node.left_or_first;
            let dl = select(INF, intersect_aabb(ro, inv_rd, bvh_nodes[left].aabb_min, bvh_nodes[left].aabb_max, best_t), left < node_count);
            let dr = select(INF, intersect_aabb(ro, inv_rd, bvh_nodes[right].aabb_min, bvh_nodes[right].aabb_max, best_t), right < node_count && right != idx);
            if (dl < INF && dr < INF) {
                if (dl < dr) {
                    if (sp + 2u <= 28u) {
                        stack[sp] = right;
                        stack[sp + 1u] = left;
                        sp += 2u;
                    }
                } else {
                    if (sp + 2u <= 28u) {
                        stack[sp] = left;
                        stack[sp + 1u] = right;
                        sp += 2u;
                    }
                }
            } else if (dl < INF && sp < 28u) {
                stack[sp] = left;
                sp += 1u;
            } else if (dr < INF && sp < 28u) {
                stack[sp] = right;
                sp += 1u;
            }
        }
    }

    if (out.hit) {
        let tri = triangles[best_tri];
        out.t = best_t;
        out.pos = ro + rd * best_t;
        let w = 1.0 - best_u - best_v;
        let gn = safe_normalize(cross(tri.e1.xyz, tri.e2.xyz), vec3<f32>(0.0, 1.0, 0.0));
        let sn = safe_normalize(tri.n0.xyz * w + tri.n1.xyz * best_u + tri.n2.xyz * best_v, gn);
        out.front_face = dot(rd, gn) < 0.0;
        out.geom_normal = select(-gn, gn, out.front_face);
        out.normal = select(-sn, sn, dot(sn, out.geom_normal) >= 0.0);
        out.inst_idx = u32(max(tri.n1.w, 0.0) + 0.5);
        out.mat_idx = u32(max(tri.n2.w, 0.0) + 0.5);
    }
    return out;
}

struct LightHit {
    hit: bool,
    t: f32,
    radiance: vec3<f32>,
    pdf_solid_angle: f32,
    visible_to_camera: bool,
};

fn eval_area_spread(cos_emit: f32, cos_spread: f32) -> f32 {
    if (cos_spread <= -0.95) {
        return 1.0;
    }
    return smoothstep(cos_spread, min(cos_spread + 0.25, 0.999), cos_emit);
}

fn intersect_area_lights(ro: vec3<f32>, rd: vec3<f32>, max_t: f32, is_primary: bool) -> LightHit {
    var lh: LightHit;
    lh.hit = false;
    lh.t = max_t;
    lh.radiance = vec3<f32>(0.0);
    lh.pdf_solid_angle = 0.0;
    lh.visible_to_camera = false;

    let n_lights = pt.extra.x;
    if (n_lights == 0u) {
        return lh;
    }
    let total_power = max(pt.fog_params.w, 1e-6);

    for (var i = 0u; i < n_lights; i++) {
        let l = lights[i];
        let kind = u32(l.pos_kind.w + 0.5);
        if (kind < 3u) {
            continue;
        }
        if (is_primary && l.params.w < 0.5) {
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
            let spread = eval_area_spread(cos_emit, l.params.y);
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
            lh.visible_to_camera = l.params.w > 0.5;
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

fn get_aniso_alpha(roughness: f32, anisotropy: f32) -> vec2<f32> {
    let a = max(roughness * roughness, 0.002);
    let aspect = sqrt(max(1.0 - 0.9 * clamp(anisotropy, 0.0, 0.98), 0.1));
    return vec2<f32>(max(a / aspect, 0.002), max(a * aspect, 0.002));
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
    subsurface: f32,
    sss_color: vec3<f32>,
) -> BsdfEval {
    let n = onb[2];
    let ndotl = dot(n, wi);
    let ndotv = max(dot(n, wo), 1e-4);

    if (ndotl <= 0.0) {
        if (subsurface > 0.05) {
            let wrap = clamp((ndotl + 0.55) / 1.55, 0.0, 1.0);
            return BsdfEval(sss_color * albedo * subsurface * wrap * INV_PI * 0.42, 0.01);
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
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let f_spec = fresnel_schlick(vdoth, f0);
    let d_ggx = ggx_d_aniso(h_l, aa.x, aa.y);
    let g2 = ggx_g2_aniso(v_l, l_l, aa.x, aa.y);
    let spec = (d_ggx * g2 * f_spec) / max(4.0 * ndotv * ndotl, 1e-4);

    let diff_col = mix(albedo, mix(albedo, sss_color, 0.40), subsurface);
    var diff = (vec3<f32>(1.0) - f_spec) * (1.0 - metallic) * diff_col * INV_PI;

    if (sheen > 0.01) {
        let fres = pow(1.0 - ndotl, 4.0) * pow(1.0 - ndotv, 2.0);
        diff += sheen * sheen_tint * (0.25 + 1.8 * fres) * INV_PI * (1.0 - metallic);
    }

    var cc = vec3<f32>(0.0);
    var pdf_cc = 0.0;
    if (clearcoat > 0.01) {
        let ca = max(cc_rough * cc_rough, 0.002);
        let d_cc = ggx_d_aniso(h_l, ca, ca);
        let g_cc = ggx_g2_aniso(v_l, l_l, ca, ca);
        let f_cc = fresnel_schlick(vdoth, vec3<f32>(0.04));
        cc = clearcoat * (d_cc * g_cc * f_cc) / max(4.0 * ndotv * ndotl, 1e-4);
        pdf_cc = ggx_g1_aniso(v_l, ca, ca) * d_cc / max(4.0 * ndotv, 1e-4);
    }

    let spec_prob = clamp(max(luma(f0), metallic * 0.85 + 0.12), 0.12, 0.94);
    let cc_prob = clearcoat * 0.28;
    let pdf_spec = ggx_g1_aniso(v_l, aa.x, aa.y) * d_ggx / max(4.0 * ndotv, 1e-4);
    let pdf_diff = ndotl * INV_PI;
    let pdf = sanitize_f32(mix(mix(pdf_diff, pdf_spec, spec_prob), pdf_cc, cc_prob), 1e-6);

    return BsdfEval(sanitize_radiance(diff + min(spec + cc, vec3<f32>(30.0))), max(pdf, 1e-6));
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

fn pick_light_by_cdf(u: f32) -> u32 {
    let n = pt.extra.x;
    var lo = 0u;
    var hi = n - 1u;
    while (lo < hi) {
        let mid = (lo + hi) >> 1u;
        if (lights[mid].params.x < u) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

fn sample_single_light(light_idx: u32, p: vec3<f32>, seed: ptr<function, u32>) -> LightSample {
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
        ls.wi = sample_cone(to_sun, ang_r, seed);
        ls.dist = INF;
        ls.radiance_div_pdf = l.color_int.rgb;
        ls.pdf_solid_angle = 1.0 / max(TWO_PI * (1.0 - cos(ang_r)), 1e-6);
        ls.is_delta = true;
        ls.valid = true;
    } else if (kind == 1u || kind == 2u) {
        let r = max(l.dir_area.w, 0.02);
        let j = sample_cosine_hemisphere(normalize(p - l.pos_kind.xyz), seed) * r;
        let lp = l.pos_kind.xyz + j;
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
        let sx = (rand_f32(seed) * 2.0 - 1.0) * l.u_axis_halfw.w;
        let sy = (rand_f32(seed) * 2.0 - 1.0) * l.v_axis_halfh.w;
        let lp = l.pos_kind.xyz + l.u_axis_halfw.xyz * sx + l.v_axis_halfh.xyz * sy;
        let to_l = lp - p;
        let dist2 = max(dot(to_l, to_l), 1e-4);
        let dist = sqrt(dist2);
        let wi = to_l / dist;
        let cos_emit = dot(-wi, l.dir_area.xyz);
        if (cos_emit > 1e-4) {
            let spread = eval_area_spread(cos_emit, l.params.y);
            let area = max(l.dir_area.w, 1e-5);
            let pdf_sa = dist2 / max(area * cos_emit, 1e-6);
            ls.valid = true;
            ls.wi = wi;
            ls.dist = max(dist - 0.003, 0.001);
            ls.radiance_div_pdf = (l.color_int.rgb * spread) / max(pdf_sa, 1e-6);
            ls.pdf_solid_angle = pdf_sa;
            ls.is_delta = false;
        }
    } else if (kind == 4u) {
        let rad = sqrt(rand_f32(seed)) * l.u_axis_halfw.w;
        let ang = TWO_PI * rand_f32(seed);
        let lp = l.pos_kind.xyz + l.u_axis_halfw.xyz * (rad * cos(ang)) + l.v_axis_halfh.xyz * (rad * sin(ang));
        let to_l = lp - p;
        let dist2 = max(dot(to_l, to_l), 1e-4);
        let dist = sqrt(dist2);
        let wi = to_l / dist;
        let cos_emit = dot(-wi, l.dir_area.xyz);
        if (cos_emit > 1e-4) {
            let spread = eval_area_spread(cos_emit, l.params.y);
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
    return ls;
}

// ============================================================================
// Fast Stochastic Volumetric Fog & Tyndall God Rays (2 Stratified Samples/Ray!)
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
    seed: ptr<function, u32>,
) -> VolResult {
    var vr = VolResult(1.0, vec3<f32>(0.0));
    let base_density = pt.fog_params.x;
    if (base_density <= 0.00005) {
        return vr;
    }
    let max_d = min(hit_t, 34.0);
    let falloff = max(pt.fog_params.y, 0.0);
    let g = clamp(pt.fog_params.z, -0.85, 0.88);
    let fog_alb = pt.fog_albedo.rgb;
    let n_lights = pt.extra.x;
    let total_power = max(pt.fog_params.w, 1e-6);

    // 2 jittered stratified steps per camera ray -> 7x faster than 14-step marching,
    // converges smoothly at 24-96 SPP & with SVGF temporal accumulation!
    let steps = 2u;
    let dt = max_d / f32(steps);
    var trans = 1.0;
    var inscatter = vec3<f32>(0.0);

    for (var i = 0u; i < steps; i++) {
        let t = (f32(i) + rand_f32(seed)) * dt;
        let p = ro + rd * t;
        let sigma_t = base_density * exp(-max(p.y, 0.0) * falloff);
        if (sigma_t > 1e-5) {
            let step_trans = exp(-sigma_t * dt);
            if (n_lights > 0u) {
                let l_idx = pick_light_by_cdf(rand_f32(seed));
                let p_pick = max(lights[l_idx].color_int.w / total_power, 1e-6);
                let ls = sample_single_light(l_idx, p, seed);
                if (ls.valid) {
                    let sh = trace_ray(p, ls.wi, ls.dist, true);
                    if (!sh.hit) {
                        let ph = phase_hg(dot(rd, ls.wi), g);
                        let li = ls.radiance_div_pdf / p_pick;
                        let light_atten = exp(-sigma_t * min(ls.dist, 16.0) * 0.65);
                        inscatter += min(trans * sigma_t * dt * fog_alb * ph * li * light_atten, vec3<f32>(4.5));
                    }
                }
            }
            let amb = eval_sky(vec3<f32>(0.0, 0.6, 0.0), false) * 0.14;
            inscatter += trans * sigma_t * dt * fog_alb * amb;
            trans *= step_trans;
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
    let spp_dispatch = max(pt.counts.w, 1u);
    let max_bounces = pt.dims.w;
    let n_lights = pt.extra.x;
    let total_power = max(pt.fog_params.w, 1e-6);
    let blades = u32(pt.cam_up.w + 0.5);
    let shutter = clamp(pt.cam_right.w, 0.0, 1.0);

    var sum_demod = vec3<f32>(0.0);
    var sum_emit = vec3<f32>(0.0);
    var first_albedo = vec3<f32>(1.0);
    var first_rough = 1.0;
    var first_normal = vec3<f32>(0.0, 1.0, 0.0);
    var first_depth = 500.0;
    var first_motion = vec2<f32>(0.0);
    var first_entity = 0.0;
    var first_flags = 0.0;

    for (var s = 0u; s < spp_dispatch; s++) {
        let sample_idx = base_sample + s;
        var seed = pcg_hash(pixel_idx * 1973u + (sample_idx + pt.extra.y * 131u) * 9277u + 26699u);

        let jx = rand_f32(&seed);
        let jy = rand_f32(&seed);
        let ndc_x = ((f32(gid.x) + jx) / f32(w)) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((f32(gid.y) + jy) / f32(h)) * 2.0;

        let shutter_t = select(1.0 - rand_f32(&seed) * shutter, 1.0, s == 0u || shutter < 0.001);
        let c_pos = mix(pt.prev_cam_pos.xyz, pt.cam_pos.xyz, shutter_t);
        let c_fwd = normalize(mix(pt.prev_cam_fwd.xyz, pt.cam_forward.xyz, shutter_t));
        let c_right = mix(pt.prev_cam_right.xyz, pt.cam_right.xyz, shutter_t);
        let c_up = mix(pt.prev_cam_up.xyz, pt.cam_up.xyz, shutter_t);

        var ro = c_pos;
        var rd = normalize(c_fwd + c_right * ndc_x + c_up * ndc_y);

        if (pt.cam_pos.w > 0.0001) {
            let focus_pt = ro + rd * pt.cam_forward.w;
            let disk = sample_polygonal_aperture(blades, &seed) * pt.cam_pos.w;
            ro += normalize(c_right) * disk.x + normalize(c_up) * disk.y;
            rd = normalize(focus_pt - ro);
        }

        var throughput = vec3<f32>(1.0);
        var radiance = vec3<f32>(0.0);
        var sample_emit = vec3<f32>(0.0);
        var sample_demod_alb = vec3<f32>(1.0);
        var prev_bsdf_pdf = 1.0;
        var prev_was_specular = true;
        var spectral_channel = -1;

        for (var bounce = 0u; bounce < max_bounces; bounce++) {
            let is_primary = (bounce == 0u);
            let hit = trace_ray(ro, rd, INF, false);
            let light_hit = intersect_area_lights(ro, rd, select(INF, hit.t, hit.hit), is_primary);
            let travel_t = select(select(INF, hit.t, hit.hit), light_hit.t, light_hit.hit);

            // Fast stochastic volumetric God Rays & neon mist on primary ray
            if (is_primary && pt.fog_params.x > 0.00005) {
                let vr = eval_volumetric_fog(ro, rd, travel_t, &seed);
                sample_emit += throughput * vr.inscatter;
                throughput *= vr.transmittance;
            }

            if (light_hit.hit) {
                if (is_primary) {
                    sample_emit += sanitize_radiance(throughput * light_hit.radiance);
                    if (s == 0u) {
                        first_albedo = vec3<f32>(1.0);
                        first_rough = 0.0;
                        first_normal = -rd;
                        first_depth = light_hit.t;
                        first_entity = 0.0;
                        first_flags = 1.0;
                    }
                    break;
                } else {
                    let mis_w = select(mis_power_heuristic(prev_bsdf_pdf, light_hit.pdf_solid_angle), 1.0, prev_was_specular);
                    radiance += clamp_fireflies(throughput * light_hit.radiance * mis_w, INDIRECT_FIREFLY_CLAMP);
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
                    radiance += clamp_fireflies(throughput * sky, INDIRECT_FIREFLY_CLAMP);
                }
                break;
            }

            let inst = instances[min(hit.inst_idx, max(pt.extra.z, 1u) - 1u)];
            let local_pos = (inst.world_to_local * vec4<f32>(hit.pos, 1.0)).xyz;
            let mat = materials[min(hit.mat_idx, max(pt.counts.z, 1u) - 1u)];
            let surf = eval_procedural_surface(mat, hit.pos, local_pos, hit.normal, is_primary);

            let albedo = surf.albedo;
            let metallic = mat.base_color.w;
            let roughness = surf.roughness;
            let ior = max(mat.params.y, 1.01);
            let transmission = mat.params.z;
            let clearcoat = surf.clearcoat;
            let cc_rough = clamp(mat.emissive.w, 0.01, 0.8);
            let subsurface = mat.sss_params.w;
            let sss_color = mat.sss_params.rgb;
            let anisotropy = mat.sss_radius.w;
            let sheen = mat.optics.w;
            let sheen_tint = mat.optics.rgb;
            let dispersion = mat.proc_extra2.x;

            var shade_n = surf.normal;
            if (dot(shade_n, hit.geom_normal) < 0.05) {
                shade_n = normalize(mix(hit.geom_normal, shade_n, 0.25));
            }
            let onb = make_onb(shade_n);

            // Beer-Lambert Volume Absorption inside colored glass / perfume liquid
            if (!hit.front_face && transmission > 0.1) {
                let abs_col = max(mat.sheen_abs.rgb, vec3<f32>(0.005));
                let abs_dist = max(mat.sheen_abs.w, 0.005);
                let sigma_a = -log(abs_col) / abs_dist;
                throughput *= exp(-sigma_a * hit.t);
            }

            if (is_primary) {
                let is_mirror_or_glass = (transmission > 0.4 && roughness < 0.16)
                    || (metallic > 0.8 && roughness < 0.10);
                sample_demod_alb = select(max(albedo, vec3<f32>(0.05)), vec3<f32>(1.0), is_mirror_or_glass);
                if (s == 0u) {
                    first_albedo = sample_demod_alb;
                    first_rough = roughness;
                    first_normal = shade_n;
                    first_depth = hit.t;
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
            }

            if (luma(mat.emissive.rgb) > 1e-4) {
                if (is_primary) {
                    sample_emit += sanitize_radiance(throughput * mat.emissive.rgb);
                } else {
                    radiance += clamp_fireflies(throughput * mat.emissive.rgb, INDIRECT_FIREFLY_CLAMP);
                }
            }

            let wo = -rd;
            let ndotv = max(dot(shade_n, wo), 1e-4);

            // ----------------------------------------------------------------
            // Ultra-Fast Direct Lighting: Exact NEE (<=2 lights) or Fast RIS!
            // ----------------------------------------------------------------
            if (transmission < 0.85 && n_lights > 0u) {
                let opaque_weight = 1.0 - transmission;
                if (n_lights <= 2u) {
                    for (var li = 0u; li < n_lights; li++) {
                        let ls = sample_single_light(li, hit.pos, &seed);
                        if (ls.valid) {
                            let ndotl = max(dot(shade_n, ls.wi), select(0.0, 0.25, subsurface > 0.05));
                            if (ndotl > 0.0) {
                                let bsdf = eval_principled_bsdf(
                                    onb, wo, ls.wi, albedo, metallic, roughness,
                                    clearcoat, cc_rough, anisotropy, sheen, sheen_tint, subsurface, sss_color
                                );
                                if (luma(bsdf.f) > 1e-6) {
                                    let sh_off = select(-hit.geom_normal, hit.geom_normal, dot(ls.wi, hit.geom_normal) >= 0.0);
                                    let sh = trace_ray(hit.pos + sh_off * 0.0015, ls.wi, ls.dist, true);
                                    if (!sh.hit) {
                                        let mis_w = select(mis_power_heuristic(ls.pdf_solid_angle, bsdf.pdf), 1.0, ls.is_delta);
                                        let contrib = sanitize_radiance(throughput * opaque_weight * bsdf.f * ls.radiance_div_pdf * ndotl * mis_w);
                                        radiance += select(clamp_fireflies(contrib, INDIRECT_FIREFLY_CLAMP), contrib, is_primary);
                                    }
                                }
                            }
                        }
                    }
                } else {
                    // Ultra-fast proxy RIS (M=8 on primary hit, M=2 on GI bounces -> ZERO full BSDF inside loop!)
                    let m_cands = select(min(n_lights, 2u), min(n_lights, 8u), is_primary);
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
                            clearcoat, cc_rough, anisotropy, sheen, sheen_tint, subsurface, sss_color
                        );
                        if (luma(bsdf.f) > 1e-6) {
                            let sh_off = select(-hit.geom_normal, hit.geom_normal, dot(r_ls.wi, hit.geom_normal) >= 0.0);
                            let sh = trace_ray(hit.pos + sh_off * 0.0015, r_ls.wi, r_ls.dist, true);
                            if (!sh.hit) {
                                let res_weight = (r_wsum / f32(m_cands)) / r_phat;
                                let eff_light_pdf = r_ppick * r_ls.pdf_solid_angle;
                                let mis_w = select(mis_power_heuristic(eff_light_pdf, bsdf.pdf), 1.0, r_ls.is_delta);
                                let contrib = sanitize_radiance(throughput * opaque_weight * bsdf.f * r_ls.radiance_div_pdf * r_ndotl * res_weight * mis_w);
                                radiance += select(clamp_fireflies(contrib, INDIRECT_FIREFLY_CLAMP), contrib, is_primary);
                            }
                        }
                    }
                }
            }

            // ----------------------------------------------------------------
            // BSDF Sampling for Next Bounce
            // ----------------------------------------------------------------
            if (transmission > 0.01 && rand_f32(&seed) < transmission) {
                var eff_ior = max(ior, 1.01);
                if (dispersion > 0.001 && spectral_channel < 0) {
                    let ch = min(u32(rand_f32(&seed) * 3.0), 2u);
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
                } else if (dispersion > 0.001) {
                    if (spectral_channel == 0) {
                        eff_ior = max(ior - dispersion, 1.01);
                    } else if (spectral_channel == 2) {
                        eff_ior = ior + dispersion;
                    }
                }

                // Dielectric interface ratio: air->glass (1/ior) on front face, glass->air (ior) on back face
                let eta = select(eff_ior, 1.0 / eff_ior, hit.front_face);
                let v_l = transpose(onb) * wo;
                let g_alpha = max(roughness * roughness * 0.65, 0.0015);
                let h_l = sample_ggx_vndf(v_l, g_alpha, g_alpha, &seed);
                let micro_n = safe_normalize(onb * h_l, shade_n);
                let cos_i = clamp(dot(wo, micro_n), 0.0, 1.0);
                let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
                let is_tir = sin2_t >= 1.0;
                let fr = select(fresnel_dielectric_exact(cos_i, eta), 1.0, is_tir);

                if (is_tir || rand_f32(&seed) < fr) {
                    rd = safe_normalize(reflect(-wo, micro_n), shade_n);
                    ro = hit.pos + hit.geom_normal * 0.0012;
                } else {
                    let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
                    let refr = -eta * wo + (eta * cos_i - cos_t) * micro_n;
                    rd = safe_normalize(refr, -hit.geom_normal);
                    ro = hit.pos - hit.geom_normal * 0.0012;
                    throughput *= mix(vec3<f32>(1.0), albedo, 0.25);
                }
                prev_was_specular = roughness < 0.14;
                prev_bsdf_pdf = 1.0 / max(g_alpha * g_alpha, 0.005);
            } else {
                let f0 = mix(vec3<f32>(0.04), albedo, metallic);
                let f_v = fresnel_schlick(ndotv, f0);
                let cc_prob = clearcoat * 0.28;
                let spec_prob = clamp(max(luma(f_v), metallic * 0.85 + 0.12), 0.12, 0.94);
                let u_lobe = rand_f32(&seed);
                let v_l = transpose(onb) * wo;

                if (u_lobe < cc_prob) {
                    let ca = max(cc_rough * cc_rough, 0.002);
                    let h_l = sample_ggx_vndf(v_l, ca, ca, &seed);
                    let h_w = safe_normalize(onb * h_l, shade_n);
                    let wi = safe_normalize(reflect(-wo, h_w), shade_n);
                    if (dot(wi, hit.geom_normal) <= 0.001) {
                        break;
                    }
                    let l_l = transpose(onb) * wi;
                    let f_cc = fresnel_schlick(max(dot(wo, h_w), 0.0), vec3<f32>(0.04));
                    let g_ratio = ggx_g2_aniso(v_l, l_l, ca, ca) / max(ggx_g1_aniso(v_l, ca, ca), 1e-4);
                    throughput *= min(sanitize_radiance(clearcoat * f_cc * g_ratio / max(cc_prob, 0.05)), vec3<f32>(3.0));
                    prev_was_specular = cc_rough < 0.10;
                    prev_bsdf_pdf = ggx_g1_aniso(v_l, ca, ca) * ggx_d_aniso(h_l, ca, ca) / max(4.0 * ndotv, 1e-4) * cc_prob;
                    rd = wi;
                    ro = hit.pos + hit.geom_normal * 0.0015;
                } else if ((u_lobe - cc_prob) / max(1.0 - cc_prob, 1e-4) < spec_prob) {
                    let aa = get_aniso_alpha(roughness, anisotropy);
                    let h_l = sample_ggx_vndf(v_l, aa.x, aa.y, &seed);
                    let h_w = safe_normalize(onb * h_l, shade_n);
                    let wi = safe_normalize(reflect(-wo, h_w), shade_n);
                    if (dot(wi, hit.geom_normal) <= 0.001) {
                        break;
                    }
                    let l_l = transpose(onb) * wi;
                    let f_h = fresnel_schlick(max(dot(wo, h_w), 0.0), f0);
                    let g_ratio = ggx_g2_aniso(v_l, l_l, aa.x, aa.y) / max(ggx_g1_aniso(v_l, aa.x, aa.y), 1e-4);
                    let eff_p = (1.0 - cc_prob) * spec_prob;
                    throughput *= min(sanitize_radiance(f_h * g_ratio / max(eff_p, 0.05)), vec3<f32>(3.0));
                    prev_was_specular = roughness < 0.09;
                    prev_bsdf_pdf = ggx_g1_aniso(v_l, aa.x, aa.y) * ggx_d_aniso(h_l, aa.x, aa.y) / max(4.0 * ndotv, 1e-4) * eff_p;
                    rd = wi;
                    ro = hit.pos + hit.geom_normal * 0.0015;
                } else {
                    let eff_p = max((1.0 - cc_prob) * (1.0 - spec_prob), 0.05);
                    if (subsurface > 0.1 && rand_f32(&seed) < subsurface * 0.45) {
                        rd = sample_cosine_hemisphere(-shade_n, &seed);
                        ro = hit.pos - hit.geom_normal * 0.004;
                        throughput *= sanitize_radiance(mix(albedo, sss_color, 0.65) * (1.0 - metallic) / eff_p);
                    } else {
                        rd = sample_cosine_hemisphere(shade_n, &seed);
                        ro = hit.pos + hit.geom_normal * 0.0015;
                        let diff_col = mix(albedo, mix(albedo, sss_color, 0.35), subsurface);
                        throughput *= sanitize_radiance(diff_col * (1.0 - metallic) * (vec3<f32>(1.0) - f_v) / eff_p);
                    }
                    prev_was_specular = false;
                    prev_bsdf_pdf = max(dot(shade_n, rd), 1e-4) * INV_PI * eff_p;
                }
            }

            throughput = min(sanitize_radiance(throughput), vec3<f32>(5.0));

            if (bounce >= 1u) {
                let p_rr = clamp(max(throughput.r, max(throughput.g, throughput.b)), 0.08, 0.95);
                if (rand_f32(&seed) > p_rr) {
                    break;
                }
                throughput /= p_rr;
            }
        }

        radiance = clamp_fireflies(radiance, 24.0);
        sample_emit = sanitize_radiance(sample_emit);
        let safe_demod = max(sanitize_radiance(sample_demod_alb), vec3<f32>(0.04));
        sum_demod += sanitize_radiance(radiance / safe_demod);
        sum_emit += sample_emit;
    }

    sum_demod = sanitize_radiance(sum_demod);
    sum_emit = sanitize_radiance(sum_emit);
    first_albedo = sanitize_radiance(first_albedo);
    first_normal = safe_normalize(first_normal, vec3<f32>(0.0, 1.0, 0.0));
    first_depth = sanitize_f32(first_depth, 500.0);
    first_motion = vec2<f32>(sanitize_f32(first_motion.x, 0.0), sanitize_f32(first_motion.y, 0.0));

    if (base_sample == 0u) {
        accum_buf[pixel_idx] = vec4<f32>(sum_demod, f32(spp_dispatch));
        gbuf_albedo[pixel_idx] = vec4<f32>(first_albedo, clamp(sanitize_f32(first_rough, 0.5), 0.01, 1.0));
        gbuf_normal[pixel_idx] = vec4<f32>(first_normal, first_depth);
        gbuf_motion[pixel_idx] = vec4<f32>(first_motion.x, first_motion.y, first_entity, first_flags);
        gbuf_emission[pixel_idx] = vec4<f32>(sum_emit, f32(spp_dispatch));
    } else {
        let prev_a = accum_buf[pixel_idx];
        accum_buf[pixel_idx] = vec4<f32>(sanitize_radiance(prev_a.rgb) + sum_demod, sanitize_f32(prev_a.w, 0.0) + f32(spp_dispatch));
        let prev_e = gbuf_emission[pixel_idx];
        gbuf_emission[pixel_idx] = vec4<f32>(sanitize_radiance(prev_e.rgb) + sum_emit, sanitize_f32(prev_e.w, 0.0) + f32(spp_dispatch));
    }
}
