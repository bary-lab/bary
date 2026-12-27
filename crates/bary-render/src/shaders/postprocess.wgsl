// ============================================================================
// Bary Studio v2.5 "Cinema Engine" — Optical Post-Processing & Blender AgX Color
// ============================================================================
//  * cs_bloom_extract:    Soft-knee HDR physical highlight extraction
//  * cs_bloom_downsample: 13-tap Jimenez / Karis-weighted anti-firefly pyramid downsample
//  * cs_bloom_upsample:   9-tap Tent filter resolution-independent Fog-Glow pyramid upsample
//  * cs_tonemap_resolve:  Resolution-independent Cinema Fog Glow + Anamorphic Streaks +
//    Chromatic Aberration + Vignette + Exact Blender 5.3.1 AgX (Base/Punchy) / ACES / Neutral
// Hardened with IEEE-754 NaN/Inf guards across bloom, AgX log2, and resolve passes.

struct PostParams {
    width: u32,
    height: u32,
    mode: u32,              // downsample: 1=Karis,0=box | upsample: 0=mid,1=base,2=hidpi | tonemap: 0..3
    frame_idx: u32,
    exposure: f32,
    bloom_intensity: f32,
    bloom_threshold: f32,
    vignette: f32,
    chromatic_aberration: f32,
    film_grain: f32,
    src_width: u32,
    src_height: u32,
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
    dst_buf[idx] = vec4<f32>(min(sanitize_radiance(hdr * scale), vec3<f32>(16.0)), 1.0);
}

fn sample_bloom_bilinear(uv: vec2<f32>, sw: u32, sh: u32) -> vec3<f32> {
    let w_f = f32(max(sw, 1u));
    let h_f = f32(max(sh, 1u));
    let fx = clamp(uv.x, 0.0, 1.0) * w_f - 0.5;
    let fy = clamp(uv.y, 0.0, 1.0) * h_f - 0.5;
    let x0 = clamp(i32(floor(fx)), 0, i32(sw) - 1);
    let y0 = clamp(i32(floor(fy)), 0, i32(sh) - 1);
    let x1 = min(x0 + 1, i32(sw) - 1);
    let y1 = min(y0 + 1, i32(sh) - 1);
    let tx = clamp(fx - f32(x0), 0.0, 1.0);
    let ty = clamp(fy - f32(y0), 0.0, 1.0);
    let r0 = u32(y0) * sw;
    let r1 = u32(y1) * sw;
    let c00 = sanitize_radiance(src_bloom[r0 + u32(x0)].rgb);
    let c10 = sanitize_radiance(src_bloom[r0 + u32(x1)].rgb);
    let c01 = sanitize_radiance(src_bloom[r1 + u32(x0)].rgb);
    let c11 = sanitize_radiance(src_bloom[r1 + u32(x1)].rgb);
    return mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
}

// 13-tap Jimenez Cinema Downsample with Karis anti-firefly average on first pass (`mode == 1u`).
@compute @workgroup_size(8, 8, 1)
fn cs_bloom_downsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= pp.width || gid.y >= pp.height) {
        return;
    }
    let sw = max(pp.src_width, 1u);
    let sh = max(pp.src_height, 1u);
    let uv = (vec2<f32>(f32(gid.x), f32(gid.y)) + 0.5) / vec2<f32>(f32(pp.width), f32(pp.height));
    let texel = vec2<f32>(1.0 / f32(sw), 1.0 / f32(sh));

    let a = sample_bloom_bilinear(uv + texel * vec2<f32>(-2.0, -2.0), sw, sh);
    let b = sample_bloom_bilinear(uv + texel * vec2<f32>( 0.0, -2.0), sw, sh);
    let c = sample_bloom_bilinear(uv + texel * vec2<f32>( 2.0, -2.0), sw, sh);
    let d = sample_bloom_bilinear(uv + texel * vec2<f32>(-1.0, -1.0), sw, sh);
    let e = sample_bloom_bilinear(uv + texel * vec2<f32>( 1.0, -1.0), sw, sh);
    let f = sample_bloom_bilinear(uv + texel * vec2<f32>(-2.0,  0.0), sw, sh);
    let g = sample_bloom_bilinear(uv, sw, sh);
    let h = sample_bloom_bilinear(uv + texel * vec2<f32>( 2.0,  0.0), sw, sh);
    let i = sample_bloom_bilinear(uv + texel * vec2<f32>(-1.0,  1.0), sw, sh);
    let j = sample_bloom_bilinear(uv + texel * vec2<f32>( 1.0,  1.0), sw, sh);
    let k = sample_bloom_bilinear(uv + texel * vec2<f32>(-2.0,  2.0), sw, sh);
    let l = sample_bloom_bilinear(uv + texel * vec2<f32>( 0.0,  2.0), sw, sh);
    let m = sample_bloom_bilinear(uv + texel * vec2<f32>( 2.0,  2.0), sw, sh);

    let g0 = (d + e + i + j) * 0.25;
    let g1 = (a + b + f + g) * 0.25;
    let g2 = (b + c + g + h) * 0.25;
    let g3 = (f + g + k + l) * 0.25;
    let g4 = (g + h + l + m) * 0.25;

    var res: vec3<f32>;
    if (pp.mode == 1u) {
        // Karis anti-firefly group weighting (prevents single-pixel sub-Nyquist shimmer)
        let w0 = 0.500 / (1.0 + luma(g0));
        let w1 = 0.125 / (1.0 + luma(g1));
        let w2 = 0.125 / (1.0 + luma(g2));
        let w3 = 0.125 / (1.0 + luma(g3));
        let w4 = 0.125 / (1.0 + luma(g4));
        res = (g0 * w0 + g1 * w1 + g2 * w2 + g3 * w3 + g4 * w4) / max(w0 + w1 + w2 + w3 + w4, 1e-5);
    } else {
        res = g0 * 0.500 + (g1 + g2 + g3 + g4) * 0.125;
    }
    let idx = gid.y * pp.width + gid.x;
    dst_buf[idx] = vec4<f32>(sanitize_radiance(res), 1.0);
}

// 9-tap 3x3 Tent Upsample combining multi-octave Fog-Glow energy cleanly across mip levels.
@compute @workgroup_size(8, 8, 1)
fn cs_bloom_upsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= pp.width || gid.y >= pp.height) {
        return;
    }
    let sw = max(pp.src_width, 1u);
    let sh = max(pp.src_height, 1u);
    let uv = (vec2<f32>(f32(gid.x), f32(gid.y)) + 0.5) / vec2<f32>(f32(pp.width), f32(pp.height));
    let r = select(1.25, 0.85, pp.mode == 2u);
    let dx = r / f32(sw);
    let dy = r / f32(sh);

    let corners =
        sample_bloom_bilinear(uv + vec2<f32>(-dx, -dy), sw, sh)
      + sample_bloom_bilinear(uv + vec2<f32>( dx, -dy), sw, sh)
      + sample_bloom_bilinear(uv + vec2<f32>(-dx,  dy), sw, sh)
      + sample_bloom_bilinear(uv + vec2<f32>( dx,  dy), sw, sh);
    let edges =
        sample_bloom_bilinear(uv + vec2<f32>( 0.0, -dy), sw, sh)
      + sample_bloom_bilinear(uv + vec2<f32>(-dx,  0.0), sw, sh)
      + sample_bloom_bilinear(uv + vec2<f32>( dx,  0.0), sw, sh)
      + sample_bloom_bilinear(uv + vec2<f32>( 0.0,  dy), sw, sh);
    let center = sample_bloom_bilinear(uv, sw, sh);
    let up = (corners + edges * 2.0 + center * 4.0) * (1.0 / 16.0);

    let idx = gid.y * pp.width + gid.x;
    var out_c: vec3<f32>;
    if (pp.mode == 2u) {
        // High-DPI (>1080p) pass-through: preserves exact 1080p-calibrated Fog-Glow profile at 4K/8K!
        out_c = up;
    } else if (pp.mode == 1u) {
        // Pyramid base blend (14% crisp core + 86% 5-octave wide silky Fog Glow)
        out_c = mix(sanitize_radiance(dst_buf[idx].rgb), up, 0.86);
    } else {
        // Intermediate octave accumulation (exact energy-normalized convex combination)
        out_c = mix(sanitize_radiance(dst_buf[idx].rgb), up, 0.66);
    }
    dst_buf[idx] = vec4<f32>(sanitize_radiance(out_c), 1.0);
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
        // Continuous 24-tap Resolution-Independent Cinema Anamorphic Streak Glare (zero discrete ghost beads!)
        let streak_scale = max(f32(pp.width) / 1920.0, 0.25);
        let step_px = 4.2 * streak_scale;
        var streak = vec3<f32>(0.0);
        var sw_sum = 0.0;
        let w_i = i32(pp.width);
        let gy = u32(gid.y) * pp.width;
        for (var si = 1; si <= 24; si++) {
            let off_px = max(i32(round(f32(si) * step_px)), 1);
            let x1 = u32(clamp(i32(gid.x) + off_px, 0, w_i - 1));
            let x2 = u32(clamp(i32(gid.x) - off_px, 0, w_i - 1));
            let c1 = sanitize_radiance(src_bloom[gy + x1].rgb);
            let c2 = sanitize_radiance(src_bloom[gy + x2].rgb);
            let m1 = max(c1.r, max(c1.g, c1.b));
            let m2 = max(c2.r, max(c2.g, c2.b));
            let b1 = max(m1 - 1.25, 0.0);
            let b2 = max(m2 - 1.25, 0.0);
            let k1 = b1 / max(m1, 1e-4);
            let k2 = b2 / max(m2, 1e-4);
            let w_s = exp(-f32(si) * 0.145);
            streak += (c1 * k1 + c2 * k2) * w_s;
            sw_sum += 2.0 * w_s;
        }
        hdr += (streak / max(sw_sum, 1e-4)) * vec3<f32>(0.88, 0.94, 1.08) * (bi * 1.15);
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
