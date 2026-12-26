// ============================================================================
// Bary Studio v2.0 "Cinema Engine" — SVGF Spatiotemporal Denoiser
// ============================================================================
// 1. cs_svgf_temporal: Exact 3D Motion Vector temporal reprojection + disocclusion
//    detection (EntityID + Normal + Depth) + luminance moments / variance tracking.
// 2. cs_svgf_atrous:   Variance-guided 4-pass Edge-Avoiding À-Trous Wavelet filter
//    on Albedo-Demodulated Irradiance, followed by crisp Albedo Re-Modulation +
//    unblurred Direct Emission recombination into linear HDR buffer!
// Hardened with IEEE-754 NaN/Inf guards so a single bad sample can never poison a tile.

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

fn luma(c: vec3<f32>) -> f32 {
    return sanitize_f32(dot(sanitize_radiance(c), vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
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
    let spp = max(sanitize_f32(acc.w, 1.0), 1.0);
    var curr_irrad = sanitize_radiance(acc.rgb / spp);
    let c_nd_raw = gbuf_normal[idx];
    let c_nd = vec4<f32>(safe_normalize(c_nd_raw.xyz, vec3<f32>(0.0, 1.0, 0.0)), max(sanitize_f32(c_nd_raw.w, 500.0), 0.0));
    let c_mot = gbuf_motion[idx];
    let c_entity = sanitize_f32(c_mot.z, 0.0);
    let is_sky_or_mirror = (u32(max(sanitize_f32(c_mot.w, 0.0), 0.0) + 0.5) & 1u) != 0u;

    let enable_svgf_clamp = (sp.pass_flags & 6u) != 0u;
    // Lightweight 3x3 same-entity + same-albedo outlier firefly clamp ONLY for SVGF mode
    // (skip in raw unbiased & bary-pro OIDN modes to preserve 100% subpixel specular micro-contrast!)
    if (enable_svgf_clamp && c_entity > 0.5) {
        let c_alb_tmp = sanitize_radiance(gbuf_albedo[idx].rgb);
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
                if (abs(sanitize_f32(gbuf_motion[n_idx].z, -1.0) - c_entity) < 0.5) {
                    let n_alb = sanitize_radiance(gbuf_albedo[n_idx].rgb);
                    let da = c_alb_tmp - n_alb;
                    if (dot(da, da) < 0.025) {
                        let na = src_a[n_idx];
                        n_sum += sanitize_radiance(na.rgb / max(sanitize_f32(na.w, 1.0), 1.0));
                        n_cnt += 1.0;
                    }
                }
            }
        }
        if (n_cnt >= 3.0) {
            let n_avg = n_sum / n_cnt;
            // Preserve crisp specular glints on smooth metals/glass while aggressively clamping matte GI fireflies
            let mul = select(2.3, 3.6, is_sky_or_mirror);
            let bias = select(0.14, 0.35, is_sky_or_mirror);
            let cap = max(n_avg * mul + vec3<f32>(bias), vec3<f32>(0.25));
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
        let mot_xy = vec2<f32>(sanitize_f32(c_mot.x, 0.0), sanitize_f32(c_mot.y, 0.0));
        let prev_f = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5) - mot_xy;
        let px = i32(floor(prev_f.x));
        let py = i32(floor(prev_f.y));
        if (px >= 0 && px < i32(w) && py >= 0 && py < i32(h)) {
            let p_idx = u32(py) * w + u32(px);
            let p_nd_raw = prev_gbuf_normal[p_idx];
            let p_nd = vec4<f32>(safe_normalize(p_nd_raw.xyz, vec3<f32>(0.0, 1.0, 0.0)), max(sanitize_f32(p_nd_raw.w, 500.0), 0.0));
            let p_mom = src_c[p_idx];
            let p_entity = sanitize_f32(p_mom.w, -1.0);

            let same_ent = abs(p_entity - c_entity) < 0.5;
            let same_norm = dot(c_nd.xyz, p_nd.xyz) > 0.90;
            let same_depth = abs(c_nd.w - p_nd.w) / max(c_nd.w, 0.1) < 0.065;

            if (same_ent && same_norm && same_depth) {
                let prev_ir = src_b[p_idx];
                let prev_rgb_ok = is_finite_f32(prev_ir.r) && is_finite_f32(prev_ir.g) && is_finite_f32(prev_ir.b);
                if (prev_rgb_ok) {
                    let prev_hist = clamp(sanitize_f32(prev_ir.w, 0.0), 0.0, 14.0);
                    history = min(prev_hist + 1.0, 14.0);
                    let alpha = clamp(max(sanitize_f32(sp.temporal_alpha, 0.2), 1.0 / max(history, 1.0)), 0.05, 1.0);
                    // Salvi / SVGF variance-guided mean +/- 1.75*sigma temporal history clamping (tighter anti-ghosting & lower flicker!)
                    var m1_n = vec3<f32>(0.0);
                    var m2_n = vec3<f32>(0.0);
                    var n_min = curr_irrad;
                    var n_max = curr_irrad;
                    for (var dy = -1; dy <= 1; dy++) {
                        for (var dx = -1; dx <= 1; dx++) {
                            let nx = clamp(i32(gid.x) + dx, 0, i32(w) - 1);
                            let ny = clamp(i32(gid.y) + dy, 0, i32(h) - 1);
                            let na = src_a[u32(ny) * w + u32(nx)];
                            let nc = sanitize_radiance(na.rgb / max(sanitize_f32(na.w, 1.0), 1.0));
                            m1_n += nc;
                            m2_n += nc * nc;
                            n_min = min(n_min, nc);
                            n_max = max(n_max, nc);
                        }
                    }
                    let mu_n = m1_n * (1.0 / 9.0);
                    let sig_n = sqrt(max(m2_n * (1.0 / 9.0) - mu_n * mu_n, vec3<f32>(0.0)));
                    let box_min = max(max(n_min, mu_n - sig_n * 1.75) - vec3<f32>(0.04), vec3<f32>(0.0));
                    let box_max = min(n_max + vec3<f32>(0.06), mu_n + sig_n * 1.75 + vec3<f32>(0.06));
                    let clamped_prev = clamp(sanitize_radiance(prev_ir.rgb), box_min, max(box_max, box_min));

                    out_irrad = sanitize_radiance(mix(clamped_prev, curr_irrad, alpha));
                    m1 = sanitize_f32(mix(sanitize_f32(p_mom.x, curr_lum), curr_lum, alpha), curr_lum);
                    m2 = sanitize_f32(mix(sanitize_f32(p_mom.y, curr_lum * curr_lum), curr_lum * curr_lum, alpha), curr_lum * curr_lum);
                }
            }
        }
    }

    // Spatial variance estimation fallback when history is short
    var variance = max(0.0, sanitize_f32(m2 - m1 * m1, 0.0));
    if (history < 3.5) {
        var s_m1 = 0.0;
        var s_m2 = 0.0;
        var w_tot = 0.0;
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                let nx = clamp(i32(gid.x) + dx, 0, i32(w) - 1);
                let ny = clamp(i32(gid.y) + dy, 0, i32(h) - 1);
                let n_idx = u32(ny) * w + u32(nx);
                let n_nd_raw = gbuf_normal[n_idx];
                let n_nd = vec4<f32>(safe_normalize(n_nd_raw.xyz, vec3<f32>(0.0, 1.0, 0.0)), max(sanitize_f32(n_nd_raw.w, 500.0), 0.0));
                if (dot(c_nd.xyz, n_nd.xyz) > 0.85 && abs(c_nd.w - n_nd.w) / max(c_nd.w, 0.1) < 0.08) {
                    let na = src_a[n_idx];
                    let nl = luma(na.rgb / max(sanitize_f32(na.w, 1.0), 1.0));
                    s_m1 += nl;
                    s_m2 += nl * nl;
                    w_tot += 1.0;
                }
            }
        }
        if (w_tot > 1.5) {
            let mu = s_m1 / w_tot;
            let sp_var = max(0.0, s_m2 / w_tot - mu * mu);
            variance = max(variance, sanitize_f32(sp_var * sp.variance_boost, 0.0));
        }
    }

    dst_a[idx] = vec4<f32>(sanitize_radiance(out_irrad), history);
    dst_b[idx] = vec4<f32>(max(m1, 0.0), max(m2, 0.0), max(sanitize_f32(variance, 0.0), 0.0), c_entity);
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
    let c_col = sanitize_radiance(center.rgb);
    let c_var = max(sanitize_f32(select(center.w, src_b[idx].z, sp.step_size == 1u), 0.0), 0.0);
    let c_alb_raw = gbuf_albedo[idx];
    let c_alb_r = vec4<f32>(sanitize_radiance(c_alb_raw.rgb), clamp(sanitize_f32(c_alb_raw.w, 0.5), 0.01, 1.0));
    let c_nd_raw = gbuf_normal[idx];
    let c_nd = vec4<f32>(safe_normalize(c_nd_raw.xyz, vec3<f32>(0.0, 1.0, 0.0)), max(sanitize_f32(c_nd_raw.w, 500.0), 0.0));
    let c_mot = gbuf_motion[idx];
    let c_entity = sanitize_f32(c_mot.z, 0.0);
    let is_sky_or_mirror = (u32(max(sanitize_f32(c_mot.w, 0.0), 0.0) + 0.5) & 1u) != 0u;

    var filtered = c_col;
    var filtered_var = c_var;

    // Preserve pure mirrors, crisp refractive glass, and crisp lights; smooth noisy volumetric sky & matte/glossy surfaces cleanly!
    let is_foggy_sky = (c_entity <= 0.5) && (c_nd.w > 400.0);
    if (enable_denoise && (c_entity > 0.5 || is_foggy_sky)) {
        // Standard SVGF 5x5 B3-Spline Wavelet Kernel (eliminates 3x3 À-Trous frequency holes & wall grids!)
        let kernel5 = array<f32, 5>(0.0625, 0.25, 0.375, 0.25, 0.0625);
        let kernel3 = array<f32, 3>(0.25, 0.5, 0.25);
        let step = i32(sp.step_size);
        let c_lum = luma(c_col);

        // Schied et al. (2017) SVGF Section 4.3: 3x3 Gaussian-filtered local variance
        // stabilizes edge-stopping weights in noisy dark volumetric mist & multi-bounce GI!
        var smooth_var = 0.0;
        var sv_w = 0.0;
        for (var vy = -1; vy <= 1; vy++) {
            for (var vx = -1; vx <= 1; vx++) {
                let gx = clamp(i32(gid.x) + vx, 0, i32(w) - 1);
                let gy = clamp(i32(gid.y) + vy, 0, i32(h) - 1);
                let g_idx = u32(gy) * w + u32(gx);
                if (abs(sanitize_f32(gbuf_motion[g_idx].z, -1.0) - c_entity) < 0.5) {
                    let g_dat = src_a[g_idx];
                    let gv = max(sanitize_f32(select(g_dat.w, src_b[g_idx].z, sp.step_size == 1u), 0.0), 0.0);
                    let gw = kernel3[vx + 1] * kernel3[vy + 1];
                    smooth_var += gv * gw;
                    sv_w += gw;
                }
            }
        }
        let eff_var = select(c_var, smooth_var / max(sv_w, 1e-5), sv_w > 1e-5);

        let glass_s = select(select(0.22, 0.45, sp.step_size == 2u), 0.78, sp.step_size == 1u);
        let rough_scale = select(mix(0.88, 1.25, smoothstep(0.02, 0.35, c_alb_r.w)), glass_s, is_sky_or_mirror && !is_foggy_sky);
        let phi_l = max((sqrt(max(eff_var, 1e-4)) * 4.2 + 0.18) * rough_scale, 0.03);

        // Edge-preserving min-abs screen-space depth gradient (Schied 2017 SVGF plane-aware depth stopping):
        // lets foreground grazing ground/road planes filter smoothly without banding across large à-trous
        // strides while preserving razor-sharp depth silhouettes on watch gears & architecture!
        var dz_dx = 0.0;
        var dz_dy = 0.0;
        if (!is_foggy_sky && c_entity > 0.5) {
            let lx = u32(max(i32(gid.x) - 1, 0));
            let rx = u32(min(i32(gid.x) + 1, i32(w) - 1));
            let ty = u32(max(i32(gid.y) - 1, 0));
            let by = u32(min(i32(gid.y) + 1, i32(h) - 1));

            let l_idx = gid.y * w + lx;
            let r_idx = gid.y * w + rx;
            let t_idx = ty * w + gid.x;
            let b_idx = by * w + gid.x;

            let l_ok = (lx != gid.x) && (abs(sanitize_f32(gbuf_motion[l_idx].z, -1.0) - c_entity) < 0.5);
            let r_ok = (rx != gid.x) && (abs(sanitize_f32(gbuf_motion[r_idx].z, -1.0) - c_entity) < 0.5);
            let t_ok = (ty != gid.y) && (abs(sanitize_f32(gbuf_motion[t_idx].z, -1.0) - c_entity) < 0.5);
            let b_ok = (by != gid.y) && (abs(sanitize_f32(gbuf_motion[b_idx].z, -1.0) - c_entity) < 0.5);

            let dl_x = c_nd.w - max(sanitize_f32(gbuf_normal[l_idx].w, c_nd.w), 0.0);
            let dr_x = max(sanitize_f32(gbuf_normal[r_idx].w, c_nd.w), 0.0) - c_nd.w;
            if (l_ok && r_ok) {
                dz_dx = select(dr_x, dl_x, abs(dl_x) < abs(dr_x));
            } else if (l_ok) {
                dz_dx = dl_x;
            } else if (r_ok) {
                dz_dx = dr_x;
            }

            let dt_y = c_nd.w - max(sanitize_f32(gbuf_normal[t_idx].w, c_nd.w), 0.0);
            let db_y = max(sanitize_f32(gbuf_normal[b_idx].w, c_nd.w), 0.0) - c_nd.w;
            if (t_ok && b_ok) {
                dz_dy = select(db_y, dt_y, abs(dt_y) < abs(db_y));
            } else if (t_ok) {
                dz_dy = dt_y;
            } else if (b_ok) {
                dz_dy = db_y;
            }

            let max_dz = max(c_nd.w * 0.08, 0.02);
            dz_dx = clamp(sanitize_f32(dz_dx, 0.0), -max_dz, max_dz);
            dz_dy = clamp(sanitize_f32(dz_dy, 0.0), -max_dz, max_dz);
        }

        // Roughness-aware normal stopping & relaxed demodulated-irradiance albedo stopping:
        // prevents bumpy wet asphalt & veined marble from collapsing filter weights to zero!
        let n_pow = select(select(26.0, 38.0, c_alb_r.w < 0.22), 96.0, is_sky_or_mirror);
        let r_stop_gain = select(4.2, 2.4, c_alb_r.w < 0.28 && !is_sky_or_mirror);
        let alb_stop_gain = select(6.0, 28.0, is_foggy_sky);

        var sum = vec3<f32>(0.0);
        var var_sum = 0.0;
        var w_sum = 0.0;

        for (var dy = -2; dy <= 2; dy++) {
            for (var dx = -2; dx <= 2; dx++) {
                let sx = clamp(i32(gid.x) + dx * step, 0, i32(w) - 1);
                let sy = clamp(i32(gid.y) + dy * step, 0, i32(h) - 1);
                let s_idx = u32(sy) * w + u32(sx);

                let s_mot = gbuf_motion[s_idx];
                if (abs(sanitize_f32(s_mot.z, -1.0) - c_entity) > 0.5) {
                    continue;
                }

                let s_dat = src_a[s_idx];
                let s_col = sanitize_radiance(s_dat.rgb);
                let s_var = max(sanitize_f32(select(s_dat.w, src_b[s_idx].z, sp.step_size == 1u), 0.0), 0.0);
                let s_nd_raw = gbuf_normal[s_idx];
                let s_nd = vec4<f32>(safe_normalize(s_nd_raw.xyz, vec3<f32>(0.0, 1.0, 0.0)), max(sanitize_f32(s_nd_raw.w, 500.0), 0.0));
                let s_alb_raw = gbuf_albedo[s_idx];
                let s_alb_rgb = sanitize_radiance(s_alb_raw.rgb);
                let s_alb_w = clamp(sanitize_f32(s_alb_raw.w, 0.5), 0.01, 1.0);

                let k_w = kernel5[dx + 2] * kernel5[dy + 2];

                let w_norm = select(pow(max(dot(c_nd.xyz, s_nd.xyz), 0.0), n_pow), 1.0, is_foggy_sky);

                let off_x = f32(sx - i32(gid.x));
                let off_y = f32(sy - i32(gid.y));
                let expected_z = c_nd.w + dz_dx * off_x + dz_dy * off_y;
                let d_dep = abs(expected_z - s_nd.w) / max(c_nd.w * 0.06, 0.025);
                let w_dep = select(exp(-min(d_dep * d_dep, 40.0)), 1.0, is_foggy_sky);

                let d_r = abs(c_alb_r.w - s_alb_w) * r_stop_gain;
                let w_rough = select(exp(-min(d_r * d_r, 40.0)), 1.0, is_foggy_sky);

                // Gentle albedo guard on demodulated irradiance (strict on foggy-sky borders,
                // smooth across veined marble, oak wood, and wet asphalt puddles!)
                let d_alb_v = c_alb_r.rgb - s_alb_rgb;
                let w_alb = exp(-min(dot(d_alb_v, d_alb_v) * alb_stop_gain, 40.0));

                let d_l = abs(c_lum - luma(s_col)) / phi_l;
                let w_lum = exp(-min(d_l, 40.0));

                let weight = sanitize_f32(k_w * w_norm * w_dep * w_rough * w_alb * w_lum, 0.0);
                if (weight > 0.0) {
                    sum += s_col * weight;
                    var_sum += s_var * weight * weight;
                    w_sum += weight;
                }
            }
        }
        if (is_finite_f32(w_sum) && w_sum > 1e-5) {
            filtered = sanitize_radiance(sum / w_sum);
            filtered_var = max(sanitize_f32(var_sum / (w_sum * w_sum), c_var), 0.0);
        }
    }

    dst_a[idx] = vec4<f32>(filtered, filtered_var);

    if (final_remod) {
        let emi_raw = gbuf_emission[idx];
        let direct_emit = sanitize_radiance(emi_raw.rgb / max(sanitize_f32(emi_raw.w, 1.0), 1.0));
        let hdr = sanitize_radiance(filtered * c_alb_r.rgb + direct_emit);
        dst_b[idx] = vec4<f32>(hdr, 1.0);
    }
}
