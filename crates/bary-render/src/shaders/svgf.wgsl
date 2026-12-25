// ============================================================================
// Bary Studio v2.0 "Cinema Engine" — SVGF Spatiotemporal Denoiser
// ============================================================================
// 1. cs_svgf_temporal: Exact 3D Motion Vector temporal reprojection + disocclusion
//    detection (EntityID + Normal + Depth) + luminance moments / variance tracking.
// 2. cs_svgf_atrous:   Variance-guided 4-pass Edge-Avoiding À-Trous Wavelet filter
//    on Albedo-Demodulated Irradiance, followed by crisp Albedo Re-Modulation +
//    unblurred Direct Emission recombination into linear HDR buffer!

struct SvgpParams {
    width: u32,
    height: u32,
    step_size: u32,
    pass_flags: u32,    // bit0 = final_remodulate, bit1 = enable_denoise, bit2 = enable_temporal, bit3 = has_prev_frame
    temporal_alpha: f32,
    variance_boost: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0) var<uniform> sp: SvgpParams;
// For cs_svgf_temporal:
//   src_a = accum_buf (demodulated irradiance sum, .w = spp)
//   src_b = prev_temporal_irrad (.rgb = irrad, .w = history_len)
//   src_c = prev_moments (.xy = (m1, m2), .zw = (prev_depth, prev_entity))
//   g_alb = gbuf_albedo (.rgb = demod_albedo, .w = roughness)
//   g_nrm = gbuf_normal (.xyz = normal, .w = depth)
//   g_mot = gbuf_motion (.xy = motion_px, .z = entity_id, .w = flags)
//   g_emi = gbuf_emission (.rgb = emit sum, .w = spp)
//   dst_a = curr_temporal_irrad (.rgb = irrad, .w = history_len)
//   dst_b = curr_moments (.xy = (m1, m2), .z = variance, .w = entity_id)
// For cs_svgf_atrous:
//   src_a = ping (.rgb = irrad, .w = variance)
//   src_b = curr_moments (unused/read)
//   src_c = prev_gbuf_normal (unused in atrous)
//   dst_a = pong (.rgb = filtered_irrad, .w = filtered_var)
//   dst_b = hdr_buf (written on final_remodulate pass: linear HDR RGBA!)

@group(0) @binding(1) var<storage, read> src_a: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> src_b: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> src_c: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> prev_gbuf_normal: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> gbuf_albedo: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> gbuf_normal: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> gbuf_motion: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read> gbuf_emission: array<vec4<f32>>;
@group(0) @binding(9) var<storage, read_write> dst_a: array<vec4<f32>>;
@group(0) @binding(10) var<storage, read_write> dst_b: array<vec4<f32>>;

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@compute @workgroup_size(8, 8, 1)
fn cs_svgf_temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = sp.width;
    let h = sp.height;
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    let idx = gid.y * w + gid.x;
    let acc = src_a[idx];
    var curr_irrad = acc.rgb / max(acc.w, 1.0);
    let c_nd = gbuf_normal[idx];
    let c_mot = gbuf_motion[idx];
    let c_entity = c_mot.z;
    let is_sky_or_mirror = c_mot.w > 0.5;

    // Lightweight 3x3 same-entity outlier firefly clamp (eliminates glass dispersion speckles without blurring reflections!)
    if (c_entity > 0.5) {
        var n_sum = vec3<f32>(0.0);
        var n_cnt = 0.0;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                if (dx == 0 && dy == 0) {
                    continue;
                }
                let nx = clamp(i32(gid.x) + dx, 0, i32(w) - 1);
                let ny = clamp(i32(gid.y) + dy, 0, i32(h) - 1);
                let n_idx = u32(ny) * w + u32(nx);
                if (abs(gbuf_motion[n_idx].z - c_entity) < 0.5) {
                    let na = src_a[n_idx];
                    n_sum += na.rgb / max(na.w, 1.0);
                    n_cnt += 1.0;
                }
            }
        }
        if (n_cnt >= 3.0) {
            let n_avg = n_sum / n_cnt;
            let cap = max(n_avg * 2.4 + vec3<f32>(0.15), vec3<f32>(0.25));
            curr_irrad = min(curr_irrad, cap);
        }
    }

    let curr_lum = luma(curr_irrad);
    let enable_temporal = (sp.pass_flags & 4u) != 0u;
    let has_prev = (sp.pass_flags & 8u) != 0u;

    var out_irrad = curr_irrad;
    var history = 1.0;
    var m1 = curr_lum;
    var m2 = curr_lum * curr_lum;

    if (enable_temporal && has_prev && !is_sky_or_mirror && c_entity > 0.5) {
        let prev_f = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5) - c_mot.xy;
        let px = i32(floor(prev_f.x));
        let py = i32(floor(prev_f.y));
        if (px >= 0 && px < i32(w) && py >= 0 && py < i32(h)) {
            let p_idx = u32(py) * w + u32(px);
            let p_nd = prev_gbuf_normal[p_idx];
            let p_mom = src_c[p_idx];
            let p_entity = p_mom.w;

            let same_ent = abs(p_entity - c_entity) < 0.5;
            let same_norm = dot(c_nd.xyz, p_nd.xyz) > 0.90;
            let same_depth = abs(c_nd.w - p_nd.w) / max(c_nd.w, 0.1) < 0.065;

            if (same_ent && same_norm && same_depth) {
                let prev_ir = src_b[p_idx];
                history = min(prev_ir.w + 1.0, 14.0);
                let alpha = max(sp.temporal_alpha, 1.0 / history);
                // Neighborhood color clamp (prevents ghosting during lighting/shadow changes)
                var n_min = curr_irrad;
                var n_max = curr_irrad;
                for (var dy = -1; dy <= 1; dy++) {
                    for (var dx = -1; dx <= 1; dx++) {
                        let nx = clamp(i32(gid.x) + dx, 0, i32(w) - 1);
                        let ny = clamp(i32(gid.y) + dy, 0, i32(h) - 1);
                        let na = src_a[u32(ny) * w + u32(nx)];
                        let nc = na.rgb / max(na.w, 1.0);
                        n_min = min(n_min, nc);
                        n_max = max(n_max, nc);
                    }
                }
                let margin = (n_max - n_min) * 0.45 + vec3<f32>(0.08);
                let clamped_prev = clamp(prev_ir.rgb, max(n_min - margin, vec3<f32>(0.0)), n_max + margin);

                out_irrad = mix(clamped_prev, curr_irrad, alpha);
                m1 = mix(p_mom.x, curr_lum, alpha);
                m2 = mix(p_mom.y, curr_lum * curr_lum, alpha);
            }
        }
    }

    // Spatial variance estimation fallback when history is short
    var variance = max(0.0, m2 - m1 * m1);
    if (history < 3.5) {
        var s_m1 = 0.0;
        var s_m2 = 0.0;
        var w_tot = 0.0;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let nx = clamp(i32(gid.x) + dx, 0, i32(w) - 1);
                let ny = clamp(i32(gid.y) + dy, 0, i32(h) - 1);
                let n_idx = u32(ny) * w + u32(nx);
                let n_nd = gbuf_normal[n_idx];
                if (dot(c_nd.xyz, n_nd.xyz) > 0.85 && abs(c_nd.w - n_nd.w) / max(c_nd.w, 0.1) < 0.08) {
                    let na = src_a[n_idx];
                    let nl = luma(na.rgb / max(na.w, 1.0));
                    s_m1 += nl;
                    s_m2 += nl * nl;
                    w_tot += 1.0;
                }
            }
        }
        if (w_tot > 1.5) {
            let mu = s_m1 / w_tot;
            let sp_var = max(0.0, s_m2 / w_tot - mu * mu);
            variance = max(variance, sp_var * sp.variance_boost);
        }
    }

    // dst_a: temporal history buffer (.rgb = irrad, .w = history_len)
    dst_a[idx] = vec4<f32>(out_irrad, history);
    // dst_b: moments & variance (.x = m1, .y = m2, .z = variance, .w = entity_id)
    dst_b[idx] = vec4<f32>(m1, m2, variance, c_entity);
}

@compute @workgroup_size(8, 8, 1)
fn cs_svgf_atrous(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = sp.width;
    let h = sp.height;
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    let idx = gid.y * w + gid.x;
    let enable_denoise = (sp.pass_flags & 2u) != 0u;
    let final_remod = (sp.pass_flags & 1u) != 0u;

    let center = src_a[idx];
    let c_col = center.rgb;
    let c_var = select(center.w, src_b[idx].z, sp.step_size == 1u);
    let c_alb_r = gbuf_albedo[idx];
    let c_nd = gbuf_normal[idx];
    let c_mot = gbuf_motion[idx];
    let c_entity = c_mot.z;
    let is_sky_or_mirror = c_mot.w > 0.5;

    var filtered = c_col;
    var filtered_var = c_var;

    // Preserve pure mirrors, crisp refractive glass, and sky with ultra-conservative filtering!
    if (enable_denoise && c_entity > 0.5) {
        let kernel = array<f32, 3>(0.25, 0.5, 0.25);
        let step = i32(sp.step_size);
        let c_lum = luma(c_col);

        // Tighter luminance sigma on glossy/mirror/glass surfaces (smooth 1px glass dispersion at step=1, razor-sharp reflections on wider passes!)
        let glass_s = select(0.15, 0.48, sp.step_size == 1u);
        let rough_scale = select(mix(0.35, 1.0, smoothstep(0.04, 0.35, c_alb_r.w)), glass_s, is_sky_or_mirror);
        let phi_l = (sqrt(max(c_var, 1e-4)) * 3.2 + 0.12) * rough_scale;

        var sum = vec3<f32>(0.0);
        var var_sum = 0.0;
        var w_sum = 0.0;

        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let sx = clamp(i32(gid.x) + dx * step, 0, i32(w) - 1);
                let sy = clamp(i32(gid.y) + dy * step, 0, i32(h) - 1);
                let s_idx = u32(sy) * w + u32(sx);

                let s_mot = gbuf_motion[s_idx];
                // Hard silhouette protection across distinct Entity IDs (ZERO halo/bleed!)
                if (abs(s_mot.z - c_entity) > 0.5) {
                    continue;
                }

                let s_dat = src_a[s_idx];
                let s_col = s_dat.rgb;
                let s_var = select(s_dat.w, src_b[s_idx].z, sp.step_size == 1u);
                let s_nd = gbuf_normal[s_idx];
                let s_alb_r = gbuf_albedo[s_idx];

                let k_w = kernel[dx + 1] * kernel[dy + 1];

                // Normal edge-stopping (strict on glossy surfaces)
                let n_pow = select(64.0, 128.0, c_alb_r.w < 0.2);
                let w_norm = pow(max(dot(c_nd.xyz, s_nd.xyz), 0.0), n_pow);

                // Depth edge-stopping
                let d_dep = abs(c_nd.w - s_nd.w) / max(c_nd.w * 0.045, 0.02);
                let w_dep = exp(-d_dep * d_dep);

                // Roughness edge-stopping (preserves sharp puddle borders on WetAsphalt!)
                let d_r = abs(c_alb_r.w - s_alb_r.w) * 8.0;
                let w_rough = exp(-d_r * d_r);

                // Variance-guided luminance edge-stopping
                let d_l = abs(c_lum - luma(s_col)) / max(phi_l, 0.02);
                let w_lum = exp(-d_l);

                let weight = k_w * w_norm * w_dep * w_rough * w_lum;
                sum += s_col * weight;
                var_sum += s_var * weight * weight;
                w_sum += weight;
            }
        }
        filtered = sum / max(w_sum, 1e-5);
        filtered_var = var_sum / max(w_sum * w_sum, 1e-5);
    }

    dst_a[idx] = vec4<f32>(filtered, filtered_var);

    if (final_remod) {
        // Re-modulate denoised irradiance with crisp Albedo + unblurred Direct Emission!
        let emi_raw = gbuf_emission[idx];
        let direct_emit = emi_raw.rgb / max(emi_raw.w, 1.0);
        let hdr = max(filtered * c_alb_r.rgb + direct_emit, vec3<f32>(0.0));
        dst_b[idx] = vec4<f32>(hdr, 1.0);
    }
}
