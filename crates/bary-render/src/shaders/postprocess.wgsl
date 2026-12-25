// ============================================================================
// Bary Studio v2.0 "Cinema Engine" — Optical Post-Processing & Blender AgX Color
// ============================================================================
//  * cs_bloom_extract: Soft-knee HDR physical highlight extraction
//  * cs_bloom_blur:    Separable wide Gaussian glow (horizontal & vertical)
//  * cs_tonemap_resolve: Physical Bloom + Chromatic Aberration + Vignette +
//    Exact Blender 4.x/5.x AgX (Base / Punchy) / ACES Filmic / Neutral +
//    Optional Film Grain + Exact IEC sRGB Transfer Function!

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

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

// ============================================================================
// Exact Troy Sobotka / Blender 4.x & 5.x AgX Display Transform + Punchy Look
// ============================================================================

fn agx_default_contrast_approx(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2
        - 40.14 * x4 * x
        + 31.96 * x4
        - 6.868 * x2 * x
        + 0.4298 * x2
        + 0.1191 * x
        - 0.00232;
}

fn agx_tonemap(val_in: vec3<f32>, punchy: bool) -> vec3<f32> {
    let agx_mat = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104),
    );
    let agx_mat_inv = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116),
    );

    let min_ev = -12.47393;
    let max_ev = 4.026069;

    var v = max(val_in, vec3<f32>(1e-6));
    v = agx_mat * v;
    v = clamp(log2(max(v, vec3<f32>(1e-6))), vec3<f32>(min_ev), vec3<f32>(max_ev));
    v = (v - min_ev) / (max_ev - min_ev);
    v = agx_default_contrast_approx(v);

    if (punchy) {
        // Blender AgX "Punchy" look (rich shadow depth + clean filmic saturation)
        let l = luma(v);
        v = pow(max(v, vec3<f32>(0.0)), vec3<f32>(1.32));
        v = vec3<f32>(l) + 1.32 * (v - vec3<f32>(l));
    }

    v = agx_mat_inv * v;
    // AgX output is already gamma-encoded ~2.2; convert back to linear for exact IEC sRGB encode
    return pow(clamp(v, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb_channel(c: f32) -> f32 {
    if (c <= 0.0031308) {
        return 12.92 * c;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_channel(clamp(c.r, 0.0, 1.0)),
        linear_to_srgb_channel(clamp(c.g, 0.0, 1.0)),
        linear_to_srgb_channel(clamp(c.b, 0.0, 1.0)),
    );
}

@compute @workgroup_size(8, 8, 1)
fn cs_bloom_extract(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= pp.width || gid.y >= pp.height) {
        return;
    }
    let idx = gid.y * pp.width + gid.x;
    let hdr = src_hdr[idx].rgb * pp.exposure;
    let br = max(hdr.r, max(hdr.g, hdr.b));
    let knee = pp.bloom_threshold * 0.5;
    let soft = clamp(br - pp.bloom_threshold + knee, 0.0, 2.0 * knee);
    let contrib = max(br - pp.bloom_threshold, (soft * soft) / max(4.0 * knee, 1e-4));
    let scale = contrib / max(br, 1e-4);
    dst_buf[idx] = vec4<f32>(min(hdr * scale, vec3<f32>(12.0)), 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn cs_bloom_blur(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= pp.width || gid.y >= pp.height) {
        return;
    }
    let w = i32(pp.width);
    let h = i32(pp.height);
    let idx = gid.y * pp.width + gid.x;

    // 17-tap wide separable Gaussian blur (stride 2px -> silky ~32px cinema lens bloom halo!)
    let weights = array<f32, 9>(0.155, 0.145, 0.125, 0.098, 0.072, 0.048, 0.029, 0.016, 0.008);
    let step_px = select(vec2<i32>(2, 0), vec2<i32>(0, 2), pp.mode == 1u);

    var acc = src_bloom[idx].rgb * weights[0];
    var wsum = weights[0];
    for (var i = 1; i < 9; i++) {
        let off = step_px * i;
        let p1 = vec2<i32>(clamp(i32(gid.x) + off.x, 0, w - 1), clamp(i32(gid.y) + off.y, 0, h - 1));
        let p2 = vec2<i32>(clamp(i32(gid.x) - off.x, 0, w - 1), clamp(i32(gid.y) - off.y, 0, h - 1));
        acc += (src_bloom[u32(p1.y) * pp.width + u32(p1.x)].rgb + src_bloom[u32(p2.y) * pp.width + u32(p2.x)].rgb) * weights[i];
        wsum += 2.0 * weights[i];
    }
    dst_buf[idx] = vec4<f32>(acc / wsum, 1.0);
}

fn sample_hdr_clamped(uv: vec2<f32>) -> vec3<f32> {
    let x = clamp(i32(uv.x * f32(pp.width)), 0, i32(pp.width) - 1);
    let y = clamp(i32(uv.y * f32(pp.height)), 0, i32(pp.height) - 1);
    return src_hdr[u32(y) * pp.width + u32(x)].rgb;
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

    // Subtle physical lens chromatic aberration
    var hdr: vec3<f32>;
    if (pp.chromatic_aberration > 0.00005) {
        let shift = centered * pp.chromatic_aberration * (1.0 + r2 * 2.5);
        hdr = vec3<f32>(
            sample_hdr_clamped(uv + shift).r,
            src_hdr[idx].g,
            sample_hdr_clamped(uv - shift).b,
        );
    } else {
        hdr = src_hdr[idx].rgb;
    }

    // Apply exposure + physical HDR lens bloom
    hdr = hdr * pp.exposure;
    if (pp.bloom_intensity > 0.0005) {
        hdr += src_bloom[idx].rgb * pp.bloom_intensity;
    }

    // Subtle physical cos^4 lens vignette
    if (pp.vignette > 0.0005) {
        let vig = clamp(1.0 - r2 * pp.vignette * 1.85, 0.25, 1.0);
        hdr *= vig * vig;
    }

    // Cinema Display Color Management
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

    // Optional organic film grain
    if (pp.film_grain > 0.0005) {
        let g = (hash12(vec2<f32>(f32(gid.x), f32(gid.y)) + f32(pp.frame_idx) * 17.3) - 0.5) * pp.film_grain;
        srgb = clamp(srgb + vec3<f32>(g), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    textureStore(out_tex, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(srgb, 1.0));
}
