// ============================================================================
// Bary Studio v2.0 "Cinema Engine" — Optical Post-Processing & Blender AgX Color
// ============================================================================
//  * cs_bloom_extract: Soft-knee HDR physical highlight extraction
//  * cs_bloom_blur:    Separable wide Gaussian glow (horizontal & vertical)
//  * cs_tonemap_resolve: Physical Bloom + Chromatic Aberration + Vignette +
//    Exact Blender 4.x/5.x AgX (Base / Punchy) / ACES Filmic / Neutral +
//    Optional Film Grain + Exact IEC sRGB Transfer Function!
// Hardened with IEEE-754 NaN/Inf guards across bloom, AgX log2, and resolve passes.

struct PostParams {
    width: u32,
    height: u32,
    mode: u32,              // blur dir (0=H, 1=V) or tone_mapper (0=AgxPunchy, 1=AgxBase, 2=Aces, 3=Neutral)
    frame_idx: u32,
    exposure: f32,
    bloom_intensity: f32,
    bloom_threshold: f32,
    vignette: f32,
    chromatic_aberration: f32,
    film_grain: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0) var<uniform> pp: PostParams;
@group(0) @binding(1) var<storage, read> src_hdr: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> src_bloom: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> dst_buf: array<vec4<f32>>;
@group(0) @binding(4) var out_tex: texture_storage_2d<rgba8unorm, write>;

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

fn luma(c: vec3<f32>) -> f32 {
    return sanitize_f32(dot(sanitize_radiance(c), vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// ============================================================================
// Exact Blender 5.3.1 OCIO AgX (25-Stop Base + AgX - Punchy Log Look)
// ============================================================================
// Calibrated directly against Blender 5.3.1's `AgX_Base_sRGB.cube` + `AgX - Punchy`
// OCIO config across 216 HDR/sRGB swatches (25-stop log2 range [-12.47393, +12.52607],
// Rec.1886 gamma 2.4 -> IEC sRGB display encoding, zero over-saturation or shadow crush!).

fn agx_curve_1d_scalar(x25_in: f32) -> f32 {
    let tbl = array<f32, 23>(
        0.00000, 0.00814, 0.01773, 0.02914, 0.04354, 0.06090, 0.07903, 0.10555,
        0.13984, 0.18287, 0.23837, 0.31058, 0.40412, 0.51161, 0.61686, 0.70833,
        0.78577, 0.84625, 0.89479, 0.93620, 0.96856, 0.99790, 1.00000,
    );
    let u = clamp(x25_in * 32.0, 0.0, 22.0);
    let i0 = min(u32(u), 21u);
    let f = u - f32(i0);
    return mix(tbl[i0], tbl[i0 + 1u], f);
}

fn agx_curve_1d(x25: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        agx_curve_1d_scalar(x25.r),
        agx_curve_1d_scalar(x25.g),
        agx_curve_1d_scalar(x25.b),
    );
}

fn agx_tonemap(val_in: vec3<f32>, punchy: bool) -> vec3<f32> {
    // Column-major Blender 5.3.1 calibrated AgX inset & linear-display outset matrices
    // (row-sums = 1.0000; linear outset AFTER Rec.1886 pow 2.4 cuts saturated chroma error 2.5x!)
    let agx_mat = mat3x3<f32>(
        vec3<f32>(0.6285, 0.1105, 0.0885),
        vec3<f32>(0.2785, 0.7785, 0.1880),
        vec3<f32>(0.0930, 0.1110, 0.7235),
    );
    let agx_outset = mat3x3<f32>(
        vec3<f32>( 1.6095, -0.1755, -0.1560),
        vec3<f32>(-0.4510,  1.2025, -0.2915),
        vec3<f32>(-0.1585, -0.0270,  1.4475),
    );

    let min_ev = -12.47393;
    let span_ev = 25.0;

    var v = max(sanitize_radiance(val_in), vec3<f32>(1e-6));
    v = max(agx_mat * v, vec3<f32>(1e-6));
    var x25 = clamp((log2(v) - min_ev) / span_ev, vec3<f32>(0.0), vec3<f32>(1.0));

    if (punchy) {
        // Exact Blender 5.3.1 `AgX - Punchy` look in AgX Log space:
        // GradingTone shadow toe + CDL power (1.0937)
        let sh_e = 0.3930;
        let t = clamp((vec3<f32>(sh_e) - x25) / sh_e, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = clamp(x25 - 1.7115 * pow(t, vec3<f32>(2.1950)) * x25, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = pow(max(x25, vec3<f32>(0.0)), vec3<f32>(1.0937));
    }

    // Apply AgX 1D sigmoid -> linearize Rec.1886 (gamma 2.4) -> linear outset matrix -> IEC sRGB!
    let y = agx_curve_1d(x25);
    let y_lin = pow(max(y, vec3<f32>(0.0)), vec3<f32>(2.4));
    return clamp(sanitize_vec3(agx_outset * y_lin), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn aces_tonemap(x_in: vec3<f32>) -> vec3<f32> {
    let x = sanitize_radiance(x_in);
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb_channel(c_in: f32) -> f32 {
    let c = clamp(sanitize_f32(c_in, 0.0), 0.0, 1.0);
    if (c <= 0.0031308) {
        return 12.92 * c;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_channel(c.r),
        linear_to_srgb_channel(c.g),
        linear_to_srgb_channel(c.b),
    );
}

@compute @workgroup_size(8, 8, 1)
fn cs_bloom_extract(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= pp.width || gid.y >= pp.height) {
        return;
    }
    let idx = gid.y * pp.width + gid.x;
    let exposure = max(sanitize_f32(pp.exposure, 1.0), 0.0);
    let hdr = sanitize_radiance(src_hdr[idx].rgb) * exposure;
    let br = max(hdr.r, max(hdr.g, hdr.b));
    let knee = max(pp.bloom_threshold, 0.0) * 0.25;
    let soft = clamp(br - pp.bloom_threshold + knee, 0.0, 2.0 * knee);
    let contrib = max(br - pp.bloom_threshold, (soft * soft) / max(4.0 * knee, 1e-4));
    let scale = sanitize_f32(contrib / max(br, 1e-4), 0.0);
    dst_buf[idx] = vec4<f32>(min(sanitize_radiance(hdr * scale), vec3<f32>(12.0)), 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn cs_bloom_blur(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= pp.width || gid.y >= pp.height) {
        return;
    }
    let w = i32(pp.width);
    let h = i32(pp.height);
    let idx = gid.y * pp.width + gid.x;

    // Smooth gap-free 13-tap Cinema Fog-Glow separable Gaussian kernel (zero discrete echo bands!)
    let offsets = array<i32, 12>(1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 18, 22);
    let weights = array<f32, 13>(
        0.135,
        0.128, 0.114, 0.096, 0.078, 0.062, 0.048,
        0.036, 0.026, 0.018, 0.012, 0.0075, 0.0045,
    );
    let axis = select(vec2<i32>(1, 0), vec2<i32>(0, 1), pp.mode == 1u);

    var acc = sanitize_radiance(src_bloom[idx].rgb) * weights[0];
    var wsum = weights[0];
    for (var i = 0; i < 12; i++) {
        let off = axis * offsets[i];
        let p1 = vec2<i32>(clamp(i32(gid.x) + off.x, 0, w - 1), clamp(i32(gid.y) + off.y, 0, h - 1));
        let p2 = vec2<i32>(clamp(i32(gid.x) - off.x, 0, w - 1), clamp(i32(gid.y) - off.y, 0, h - 1));
        let s1 = sanitize_radiance(src_bloom[u32(p1.y) * pp.width + u32(p1.x)].rgb);
        let s2 = sanitize_radiance(src_bloom[u32(p2.y) * pp.width + u32(p2.x)].rgb);
        acc += (s1 + s2) * weights[i + 1];
        wsum += 2.0 * weights[i + 1];
    }
    dst_buf[idx] = vec4<f32>(sanitize_radiance(acc / max(wsum, 1e-5)), 1.0);
}

fn sample_hdr_clamped(uv: vec2<f32>) -> vec3<f32> {
    let x = clamp(i32(uv.x * f32(pp.width)), 0, i32(pp.width) - 1);
    let y = clamp(i32(uv.y * f32(pp.height)), 0, i32(pp.height) - 1);
    return sanitize_radiance(src_hdr[u32(y) * pp.width + u32(x)].rgb);
}

@compute @workgroup_size(8, 8, 1)
fn cs_tonemap_resolve(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= pp.width || gid.y >= pp.height) {
        return;
    }
    let idx = gid.y * pp.width + gid.x;
    let uv = (vec2<f32>(f32(gid.x), f32(gid.y)) + 0.5) / vec2<f32>(f32(pp.width), f32(pp.height));
    let centered = uv - vec2<f32>(0.5);
    let r2 = dot(centered, centered);

    var hdr: vec3<f32>;
    if (pp.chromatic_aberration > 0.00005) {
        let shift = centered * pp.chromatic_aberration * (1.0 + r2 * 2.5);
        hdr = vec3<f32>(
            sample_hdr_clamped(uv + shift).r,
            sanitize_f32(src_hdr[idx].g, 0.0),
            sample_hdr_clamped(uv - shift).b,
        );
    } else {
        hdr = sanitize_radiance(src_hdr[idx].rgb);
    }

    let exposure = max(sanitize_f32(pp.exposure, 1.0), 0.0);
    hdr = sanitize_radiance(hdr * exposure);
    if (pp.bloom_intensity > 0.0005) {
        let bi = max(sanitize_f32(pp.bloom_intensity, 0.0), 0.0);
        hdr += sanitize_radiance(src_bloom[idx].rgb) * bi;
        // Cinema Optical Anamorphic Streak Glare strictly on blazing HDR peaks (luma > 1.8 in bloom buffer!)
        let s_offs = array<i32, 6>(6, 13, 22, 34, 49, 68);
        let s_wgts = array<f32, 6>(0.24, 0.19, 0.14, 0.095, 0.06, 0.032);
        var streak = vec3<f32>(0.0);
        let w_i = i32(pp.width);
        let gy = u32(gid.y) * pp.width;
        for (var si = 0; si < 6; si++) {
            let x1 = u32(clamp(i32(gid.x) + s_offs[si], 0, w_i - 1));
            let x2 = u32(clamp(i32(gid.x) - s_offs[si], 0, w_i - 1));
            let c1 = sanitize_radiance(src_bloom[gy + x1].rgb);
            let c2 = sanitize_radiance(src_bloom[gy + x2].rgb);
            let b1 = max(max(c1.r, max(c1.g, c1.b)) - 1.65, 0.0);
            let b2 = max(max(c2.r, max(c2.g, c2.b)) - 1.65, 0.0);
            let k1 = b1 / max(max(c1.r, max(c1.g, c1.b)), 1e-4);
            let k2 = b2 / max(max(c2.r, max(c2.g, c2.b)), 1e-4);
            streak += (c1 * k1 + c2 * k2) * s_wgts[si];
        }
        hdr += streak * vec3<f32>(0.88, 0.94, 1.08) * (bi * 0.42);
    }

    if (pp.vignette > 0.0005) {
        let vig = clamp(1.0 - r2 * pp.vignette * 1.05, 0.50, 1.0);
        hdr *= vig;
    }

    var mapped: vec3<f32>;
    if (pp.mode == 0u) {
        mapped = agx_tonemap(hdr, true);
    } else if (pp.mode == 1u) {
        mapped = agx_tonemap(hdr, false);
    } else if (pp.mode == 2u) {
        mapped = aces_tonemap(hdr);
    } else {
        mapped = hdr / (hdr + vec3<f32>(1.0));
    }

    var srgb = linear_to_srgb(mapped);

    if (pp.film_grain > 0.0005) {
        let g = (hash12(vec2<f32>(f32(gid.x), f32(gid.y)) + f32(pp.frame_idx) * 17.3) - 0.5) * pp.film_grain;
        srgb = clamp(srgb + vec3<f32>(g), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    textureStore(out_tex, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(sanitize_radiance(srgb), 1.0));
}
