// ============================================================================
// Shared Bounce-Aware GPU 3D Procedural Micro-Surface Engine
// (Single Source of Truth compiled into both `pathtrace.wgsl` and `pbr.wgsl`)
// ============================================================================

const PROC_PI: f32 = 3.14159265359;

fn proc_safe_norm(v: vec3<f32>, fb: vec3<f32>) -> vec3<f32> {
    let len2 = dot(v, v);
    if (!(len2 > 1e-12)) {
        return fb;
    }
    return v * inverseSqrt(len2);
}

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
        let q = p * scale;
        let turb = fbm3d(q, oct) * detail;
        let vein = abs(sin((q.x + q.z * 0.65 + q.y * 0.35) * 2.8 + turb));
        let micro = abs(sin((q.x * 2.1 - q.z * 1.4 + q.y * 0.7) * 3.1 + turb * 1.45));
        let primary_v = pow(vein, 0.24);
        let secondary_v = pow(micro, 0.16);
        return clamp(min(primary_v, 0.35 + 0.65 * secondary_v), 0.0, 1.0);
    } else if (kind == 2u) {
        let plank_x = p.x * 1.15;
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
        let c = cos(extra);
        let s = sin(extra);
        let rx = p.x * c - p.z * s;
        let rz = p.x * s + p.z * c;
        return fbm3d(vec3<f32>(rx * scale * 0.08, p.y * scale * 0.9, rz * scale * 0.9), min(oct, 3u));
    } else if (kind == 4u) {
        return fbm3d(p * scale, min(oct, 3u));
    } else if (kind == 5u) {
        return fbm3d(p * scale, min(oct, 3u));
    } else if (kind == 6u) {
        let u = sin(p.x * scale * PROC_PI) * sin(p.z * scale * PROC_PI + p.y * scale * 0.5);
        return clamp(0.5 + 0.14 * u + (noise3d(p * scale * 0.35) - 0.5) * 0.22, 0.0, 1.0);
    } else if (kind == 7u) {
        return fbm3d(p * scale * 0.5, min(oct, 2u));
    } else if (kind == 8u) {
        let uv = vec2<f32>(p.x + p.y * 0.5, p.z + p.y * 0.5) * scale;
        let cell = floor(uv);
        let f = fract(uv);
        let diag = ((i32(cell.x) + i32(cell.y)) & 3);
        let is_warp = diag < 2;
        let strand = select(sin(f.y * PROC_PI), sin(f.x * PROC_PI), is_warp);
        let cross_s = select(sin(f.x * PROC_PI), sin(f.y * PROC_PI), is_warp);
        let shade = select(0.32, 0.78, is_warp);
        return clamp(shade * (0.65 + 0.35 * strand) * (0.75 + 0.25 * cross_s), 0.0, 1.0);
    } else if (kind == 9u) {
        let q = vec2<f32>(p.x, p.z) * scale;
        let chop = clamp(detail, 0.1, 1.5);
        let swell = sin(q.x * 1.35 + q.y * 0.72) * 0.18 + sin(q.x * -0.92 + q.y * 1.58 + 1.3) * 0.14;
        let cap1 = (fbm3d(vec3<f32>(q.x * 1.65, 0.37, q.y * 1.65), min(oct, 3u)) - 0.5) * 0.95 * chop;
        let cap2 = (noise3d(vec3<f32>(q.x * 4.40, 1.71, q.y * 4.40)) - 0.5) * 0.32 * chop;
        return clamp(0.5 + (swell + cap1 + cap2) * 0.65, 0.0, 1.0);
    } else if (kind == 10u) {
        let stripe_pos = p.x * scale;
        let band = fract(stripe_pos);
        let arch = sin(band * PROC_PI);
        let micro = sin(p.z * scale * 9.0 + arch * 1.8) * 0.12;
        return clamp(0.28 + 0.62 * arch + micro, 0.0, 1.0);
    } else if (kind == 11u) {
        let n1 = fbm3d(p * scale * 2.2, min(oct, 3u));
        let n2 = noise3d(p * scale * 9.5);
        return clamp(n1 * 0.72 + n2 * 0.28, 0.0, 1.0);
    } else if (kind == 12u) {
        let q = p * scale;
        let f1 = 1.0 - abs(noise3d(q * 2.4) * 2.0 - 1.0);
        let f2 = 1.0 - abs(noise3d(q * 5.8 + vec3<f32>(7.1, 3.3, 11.9)) * 2.0 - 1.0);
        let ridged = (f1 * f1 * 0.62 + f2 * f2 * 0.38);
        let fine = fbm3d(q * 3.8, min(oct, 4u));
        let grit = noise3d(q * 18.0) * 0.16 + noise3d(q * 42.0) * 0.08;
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

fn eval_procedural_surface_raw(
    base_col: vec3<f32>,
    base_rough: f32,
    base_cc: f32,
    proc_meta: vec4<f32>,
    proc_extra: vec4<f32>,
    extra2: f32,
    world_pos: vec3<f32>,
    local_pos: vec3<f32>,
    base_n: vec3<f32>,
    is_primary: bool,
) -> SurfaceEval {
    var res: SurfaceEval;
    res.albedo = base_col;
    res.roughness = clamp(base_rough, 0.012, 1.0);
    res.normal = base_n;
    res.clearcoat = base_cc;

    let kind = u32(proc_meta.x + 0.5);
    if (kind == 0u) {
        return res;
    }
    let scale = max(proc_meta.y, 0.02);
    let detail = proc_meta.z;
    let bump = proc_meta.w;
    let sec_col = proc_extra.rgb;
    let r_var = proc_extra.w;
    let oct = select(2u, 4u, is_primary);

    let p = select(local_pos, world_pos, kind == 4u || kind == 2u || kind == 5u || kind == 9u || kind == 11u || kind == 12u);
    let h0 = eval_proc_height(kind, p, scale, detail, extra2, oct);

    if (kind == 1u) {
        let vein_mask = smoothstep(0.32, 0.80, h0);
        res.albedo = mix(sec_col, base_col, vein_mask);
        res.roughness = clamp(base_rough + (1.0 - vein_mask) * r_var, 0.02, 0.95);
    } else if (kind == 2u) {
        let plank_id = hash31(vec3<f32>(floor(p.x * 1.15), floor(p.z * 0.35), 1.0));
        let tint = 0.88 + plank_id * 0.24;
        res.albedo = mix(sec_col, base_col, h0) * tint;
        res.roughness = clamp(base_rough + (0.5 - h0) * r_var + (plank_id - 0.5) * 0.08, 0.10, 0.88);
    } else if (kind == 3u) {
        res.albedo = base_col * (0.94 + h0 * 0.12);
        res.roughness = clamp(base_rough + (h0 - 0.5) * r_var, 0.03, 0.85);
    } else if (kind == 4u) {
        let puddle_noise = fbm3d(vec3<f32>(p.x * 0.44, 0.0, p.z * 0.44), select(2u, 3u, is_primary));
        let puddle = smoothstep(r_var - 0.08, r_var + 0.08, puddle_noise);
        let damp = smoothstep(r_var - 0.24, r_var + 0.04, puddle_noise);
        let dry_col = base_col * (0.86 + h0 * 0.28);
        res.albedo = mix(dry_col, dry_col * 0.62, damp);
        let damp_rough = clamp(base_rough + 0.22 + (h0 - 0.5) * 0.14, 0.22, 0.68);
        res.roughness = mix(damp_rough, max(extra2, 0.012), puddle);
        res.clearcoat = mix(base_cc * 0.08, max(base_cc, 0.85), puddle);
        if (is_primary) {
            let eff_bump = bump * (1.0 - puddle) * (1.0 - puddle);
            if (eff_bump > 0.002) {
                let eps = 0.006;
                let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 2u) - h0;
                let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 2u) - h0;
                let inv_s = 1.0 / max(scale * 0.38, 1.0);
                let grad = vec3<f32>(gx, 0.0, gz) * (inv_s / eps);
                let surf_grad = grad - base_n * dot(grad, base_n);
                res.normal = proc_safe_norm(base_n - surf_grad * eff_bump * 0.042, base_n);
            }
        }
        return res;
    } else if (kind == 5u) {
        res.albedo = mix(sec_col, base_col, h0);
        res.roughness = clamp(base_rough + (h0 - 0.5) * r_var, 0.18, 0.96);
    } else if (kind == 6u) {
        res.albedo = mix(sec_col, base_col, h0);
    } else if (kind == 7u) {
        res.roughness = clamp(base_rough + (h0 - 0.45) * r_var, 0.015, 0.92);
    } else if (kind == 8u) {
        res.albedo = base_col * (0.58 + h0 * 1.05);
        res.roughness = clamp(base_rough + (0.55 - h0) * r_var, 0.08, 0.65);
    } else if (kind == 9u) {
        res.roughness = clamp(base_rough, 0.008, 0.15);
        if (is_primary && bump > 0.001) {
            let eps = 0.010;
            let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 3u) - h0;
            let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 3u) - h0;
            let grad = vec3<f32>(gx, 0.0, gz) / eps;
            let surf_grad = grad - base_n * dot(grad, base_n);
            res.normal = proc_safe_norm(base_n - surf_grad * bump * 0.13, base_n);
        }
        return res;
    } else if (kind == 10u) {
        res.albedo = base_col * (0.86 + h0 * 0.24);
        res.roughness = clamp(base_rough + (0.5 - h0) * r_var, 0.04, 0.55);
    } else if (kind == 11u) {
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
        res.albedo = base_col * clamp(grime_mod * cavity, 0.25, 1.15);
        res.roughness = clamp(base_rough + (0.52 - h0) * r_var + (1.0 - seam) * 0.28 + (cell_id - 0.5) * 0.08, 0.04, 0.96);
        if (is_primary && bump > 0.002) {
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
            res.normal = proc_safe_norm(base_n - surf_grad * bump * 0.045, base_n);
        }
        return res;
    } else if (kind == 12u) {
        res.albedo = base_col * clamp(0.58 + h0 * 0.84, 0.28, 1.30);
        res.roughness = clamp(base_rough + (0.5 - h0) * r_var, 0.48, 0.98);
        if (is_primary && bump > 0.002) {
            let eps = 0.025;
            let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 4u) - h0;
            let gy = eval_proc_height(kind, p + vec3<f32>(0.0, eps, 0.0), scale, detail, extra2, 4u) - h0;
            let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 4u) - h0;
            let grad = vec3<f32>(gx, gy, gz) / eps;
            let surf_grad = grad - base_n * dot(grad, base_n);
            res.normal = proc_safe_norm(base_n - surf_grad * bump * 0.18, base_n);
        }
        return res;
    }

    if (is_primary && bump > 0.002) {
        let eps = 0.0035;
        let gx = eval_proc_height(kind, p + vec3<f32>(eps, 0.0, 0.0), scale, detail, extra2, 2u) - h0;
        let gy = eval_proc_height(kind, p + vec3<f32>(0.0, eps, 0.0), scale, detail, extra2, 2u) - h0;
        let gz = eval_proc_height(kind, p + vec3<f32>(0.0, 0.0, eps), scale, detail, extra2, 2u) - h0;
        let inv_s = 1.0 / max(scale * 0.35, 1.0);
        let grad = vec3<f32>(gx, gy, gz) * (inv_s / eps);
        let surf_grad = grad - base_n * dot(grad, base_n);
        res.normal = proc_safe_norm(base_n - surf_grad * bump * 0.055, base_n);
    }
    return res;
}

// ============================================================================
// Shared Multiple-Scattering Nishita Rayleigh + Mie Physical Sky Atmosphere
// (Single Source of Truth compiled into `pathtrace.wgsl`, `pbr.wgsl`, `sky.wgsl`)
// ============================================================================
fn eval_nishita_sky_core(
    dir: vec3<f32>,
    sun_dir_in: vec3<f32>,
    turbidity_in: f32,
    ozone_in: f32,
    sky_scale_in: f32,
    sun_rgb: vec3<f32>,
    sun_ang_r: f32,
    sun_int: f32,
    include_sun_disk: bool,
) -> vec3<f32> {
    let sun_dir = proc_safe_norm(sun_dir_in, vec3<f32>(0.0, 1.0, 0.0));
    let sun_elev = sun_dir.y;
    let cos_theta = clamp(dir.y, -1.0, 1.0);
    let cos_gamma = clamp(dot(dir, sun_dir), -1.0, 1.0);
    let turbidity = clamp(turbidity_in, 1.2, 10.0);
    let ozone = clamp(ozone_in, 0.0, 3.0);
    let sky_scale = max(sky_scale_in, 0.25);

    let sun_y = max(sun_elev, 0.02);
    let sun_air_mass = 1.0 / (sun_y + 0.15 * pow(max(sun_y * 90.0 + 3.885, 0.5), -1.253));
    let beta_r = vec3<f32>(0.058, 0.135, 0.331);
    let beta_m = vec3<f32>(0.021) * turbidity * 0.55;
    let beta_o = vec3<f32>(0.006, 0.018, 0.001) * ozone;
    let tau_sun = exp(-(beta_r + beta_m + beta_o) * sun_air_mass * 0.48);

    let y_clamped = max(cos_theta, 0.012);
    let air_mass = 1.0 / (y_clamped + 0.15 * pow(max(y_clamped * 90.0 + 3.885, 0.5), -1.253));
    let tau_view = exp(-(beta_r + beta_m + beta_o) * air_mass * 0.40);

    let phase_r = (3.0 / (16.0 * PROC_PI)) * (1.0 + cos_gamma * cos_gamma);
    let g = 0.76;
    let phase_m = ((1.0 - g * g) / (4.0 * PROC_PI)) / pow(max(1.0 + g * g - 2.0 * g * cos_gamma, 0.003), 1.5);

    let ext_total = max(beta_r + beta_m + beta_o, vec3<f32>(1e-4));
    let inscatter_f = (vec3<f32>(1.0) - tau_view) / ext_total;
    let direct_sky = (beta_r * phase_r * 1.45 + beta_m * phase_m * 0.95) * inscatter_f * tau_sun * 15.5;
    let multi_scatter = vec3<f32>(0.48, 0.88, 1.62) * (0.42 + 0.58 * pow(y_clamped, 0.35)) * (0.32 + 0.68 * clamp(sun_elev * 2.4 + 0.15, 0.08, 1.0));
    var sky = direct_sky + multi_scatter;

    let sunset_factor = clamp(1.0 - sun_elev * 2.2, 0.0, 1.0);
    let horizon_band = exp(-y_clamped * 5.8);
    let mie_horizon = vec3<f32>(1.38, 1.22, 1.00) * horizon_band * (0.55 + 0.45 * clamp(sun_elev * 3.0, 0.15, 1.0));
    sky += mie_horizon + vec3<f32>(1.55, 0.86, 0.40) * sunset_factor * horizon_band * (0.30 + 0.70 * max(cos_gamma, 0.0)) * 1.25;
    sky *= sky_scale * 2.38;

    if (cos_theta < 0.0) {
        let g_fade = smoothstep(0.0, 0.065, -cos_theta);
        let ground_base = vec3<f32>(0.085, 0.105, 0.145) * sky_scale * (0.45 + 0.55 * sun_y);
        return mix(sky * 0.52, ground_base, g_fade);
    }

    if (include_sun_disk) {
        let ang_r = max(sun_ang_r, 0.0046);
        if (cos_gamma > cos(ang_r)) {
            sky += sun_rgb * tau_sun * max(sun_int, 1.0) * 85.0;
        }
    }
    return max(sky, vec3<f32>(0.0));
}

// Shared Blender 5.3.1 25-stop AgX Punchy/Base/ACES/Neutral tone mapping & IEC 61966-2-1 sRGB EOTF
fn agx_curve_1d_scalar(x25_in: f32) -> f32 {
    var tbl = array<f32, 23>(
        0.00000, 0.00814, 0.01773, 0.02914, 0.04354, 0.06090, 0.07903, 0.10555,
        0.13984, 0.18287, 0.23837, 0.31058, 0.40412, 0.51161, 0.61686, 0.70833,
        0.78577, 0.84625, 0.89479, 0.93620, 0.96856, 0.99790, 1.00000,
    );
    let u = clamp(x25_in * 32.0, 0.0, 22.0);
    let i0 = min(u32(u), 21u);
    return mix(tbl[i0], tbl[i0 + 1u], u - f32(i0));
}

fn agx_tonemap(val_in: vec3<f32>, punchy: bool) -> vec3<f32> {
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
    let safe_in = select(vec3<f32>(0.0), clamp(val_in, vec3<f32>(0.0), vec3<f32>(256.0)), val_in == val_in);
    var v = max(agx_mat * max(safe_in, vec3<f32>(1e-6)), vec3<f32>(1e-6));
    var x25 = clamp((log2(v) + 12.47393) / 25.0, vec3<f32>(0.0), vec3<f32>(1.0));
    if (punchy) {
        let t = clamp((vec3<f32>(0.3930) - x25) / 0.3930, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = clamp(x25 - 1.7115 * pow(t, vec3<f32>(2.1950)) * x25, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = pow(max(x25, vec3<f32>(0.0)), vec3<f32>(1.0937));
    }
    let y = vec3<f32>(agx_curve_1d_scalar(x25.r), agx_curve_1d_scalar(x25.g), agx_curve_1d_scalar(x25.b));
    return clamp(agx_outset * pow(max(y, vec3<f32>(0.0)), vec3<f32>(2.4)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn apply_tone_map(val_in: vec3<f32>, tm_mode: u32) -> vec3<f32> {
    if (tm_mode == 0u) {
        return agx_tonemap(val_in, true);
    }
    if (tm_mode == 1u) {
        return agx_tonemap(val_in, false);
    }
    let x = select(vec3<f32>(0.0), clamp(val_in, vec3<f32>(0.0), vec3<f32>(256.0)), val_in == val_in);
    if (tm_mode == 2u) {
        return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return clamp(x / (x + vec3<f32>(1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb_ch(c_in: f32) -> f32 {
    let c = clamp(select(0.0, c_in, c_in == c_in), 0.0, 1.0);
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, 12.92 * c, c <= 0.0031308);
}

fn linear_to_srgb(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(linear_to_srgb_ch(v.r), linear_to_srgb_ch(v.g), linear_to_srgb_ch(v.b));
}

// Shared optical lens vignette & film grain (single source of truth for PBR viewport & GPU path tracer)
fn apply_cinema_vignette(hdr: vec3<f32>, uv: vec2<f32>, vignette: f32) -> vec3<f32> {
    if (vignette <= 0.0005) {
        return hdr;
    }
    let d = uv - vec2<f32>(0.5);
    return hdr * clamp(1.0 - dot(d, d) * vignette * 1.05, 0.50, 1.0);
}

fn apply_cinema_grain(srgb: vec3<f32>, px: vec2<f32>, film_grain: f32) -> vec3<f32> {
    if (film_grain <= 0.0005) {
        return srgb;
    }
    var p3 = fract(vec3<f32>(px.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    let g = (fract((p3.x + p3.y) * p3.z) - 0.5) * film_grain;
    return clamp(srgb + vec3<f32>(g), vec3<f32>(0.0), vec3<f32>(1.0));
}
