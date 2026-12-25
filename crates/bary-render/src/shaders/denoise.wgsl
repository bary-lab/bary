// GPU Compute Edge-Avoiding À-Trous Wavelet Denoiser + ACES Filmic sRGB Display Resolve.
// Guided by World Normal, Albedo, and Depth AOVs so crisp silhouettes and specular details remain razor-sharp!

struct DenoiseParams {
    width: u32,
    height: u32,
    step_size: u32,
    final_pass: u32,    // 1 = apply ACES + linear-to-sRGB and write output texture
    exposure: f32,
    enable_denoise: u32,
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var<uniform> dp: DenoiseParams;
@group(0) @binding(1) var<storage, read> src_buf: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> gbuf_albedo: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> gbuf_normal: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> dst_buf: array<vec4<f32>>;
@group(0) @binding(5) var out_tex: texture_storage_2d<rgba8unorm, write>;

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn read_linear(idx: u32) -> vec3<f32> {
    let v = src_buf[idx];
    // On first pass (step_size == 1), src_buf is accum_buf whose .w holds sample count.
    // On subsequent ping-pong passes (step_size > 1), .w == 1.0 already normalized.
    return v.rgb / max(v.w, 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn cs_denoise(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = dp.width;
    let h = dp.height;
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    let idx = gid.y * w + gid.x;
    let center_col = read_linear(idx);

    var filtered = center_col;

    if (dp.enable_denoise != 0u) {
        let c_alb = gbuf_albedo[idx].rgb;
        let c_nd = gbuf_normal[idx];
        let c_norm = c_nd.xyz;
        let c_depth = c_nd.w;

        // 3x3 B3-spline wavelet kernel weights
        let kernel = array<f32, 3>(0.25, 0.5, 0.25);
        let step = i32(dp.step_size);

        var sum = vec3<f32>(0.0);
        var w_sum = 0.0;

        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let sx = clamp(i32(gid.x) + dx * step, 0, i32(w) - 1);
                let sy = clamp(i32(gid.y) + dy * step, 0, i32(h) - 1);
                let s_idx = u32(sy) * w + u32(sx);

                let s_col = read_linear(s_idx);
                let s_alb = gbuf_albedo[s_idx].rgb;
                let s_nd = gbuf_normal[s_idx];

                let k_w = kernel[dx + 1] * kernel[dy + 1];

                // Edge-stopping weights
                let d_col = length(center_col - s_col);
                let w_col = exp(-(d_col * d_col) / (0.65 * f32(dp.step_size) + 0.2));

                let d_norm = max(0.0, 1.0 - dot(c_norm, s_nd.xyz));
                let w_norm = exp(-d_norm * 18.0);

                let d_alb = length(c_alb - s_alb);
                let w_alb = exp(-(d_alb * d_alb) * 14.0);

                let d_dep = abs(c_depth - s_nd.w) / max(c_depth * 0.08, 0.05);
                let w_dep = exp(-d_dep * d_dep);

                let weight = k_w * w_col * w_norm * w_alb * w_dep;
                sum += s_col * weight;
                w_sum += weight;
            }
        }
        filtered = sum / max(w_sum, 1e-5);
    }

    dst_buf[idx] = vec4<f32>(filtered, 1.0);

    if (dp.final_pass != 0u) {
        let mapped = aces_tonemap(filtered * dp.exposure);
        let srgb = pow(max(mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        textureStore(out_tex, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(srgb, 1.0));
    }
}
