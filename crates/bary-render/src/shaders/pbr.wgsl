struct CameraUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,     // xyz = pos, w = exposure
    params: vec4<f32>,         // x = shading_mode (u32 bits as f32), y = ambient_intensity, z = near, w = far
    sky_zenith: vec4<f32>,     // rgb = zenith, w = light_count
    sky_horizon: vec4<f32>,    // rgb = horizon, w = sky_model (0=StudioGradient, 1=Nishita, 2=SoftboxDome, 3=NightCity, 4=BlackStudio)
    ground_color: vec4<f32>,   // rgb = ground, w = tone_mapper (0=AgxPunchy, 1=AgxBase, 2=AcesFilmic, 3=Neutral)
    sun_dir_color: vec4<f32>,  // xyz = sun dir (towards light), w = hdri_max_mip (>0.5 when active)
    light_view_proj: mat4x4<f32>,
    light_view_proj_near: mat4x4<f32>,
    spot_shadow_view_proj: mat4x4<f32>,
    spot_shadow_params: vec4<f32>, // x = spot_idx, y = depth_bias, z = inv_spot_size, w = enabled (>0.5)
    fog_params: vec4<f32>,         // x = fog_density, y = fog_height_falloff, z = fog_anisotropy_g, w = pad
    fog_albedo: vec4<f32>,         // rgb = linear fog_albedo, w = pad
};

struct GpuLight {
    pos_kind: vec4<f32>,      // xyz = pos, w = kind (0=dir, 1=point, 2=spot, 3=rect_area, 4=disk_area)
    dir_range: vec4<f32>,     // xyz = dir (light travels toward), w = range
    color_int: vec4<f32>,     // rgb = color, w = effective radiometric intensity
    spot_params: vec4<f32>,   // punctual: x=cos_inner, y=cos_outer; area: x=cos_half_spread, y=area; z=cast_shadows, w=enabled
    area_u: vec4<f32>,        // xyz = normalized emitter tangent U, w = half_width / radius
    area_v: vec4<f32>,        // xyz = normalized emitter bitangent V, w = half_height / radius
};

struct ModelUniform {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    entity_meta: vec4<f32>,   // rgb = entity_id_color, w = bit0: selected, bit1: has_opaque_backdrop
};

struct MaterialUniform {
    base_color: vec4<f32>,
    pbr_params: vec4<f32>,    // x = metallic, y = roughness, z = clearcoat, w = clearcoat_roughness
    emissive: vec4<f32>,      // rgb = linear emissive * strength, w = transmission
    extra: vec4<f32>,         // x = ior, y = has_albedo_tex, z = has_normal_tex, w = has_mr_tex
    khr_flags: vec4<f32>,     // x = unlit, y = alpha_mode (0/1/2), z = alpha_cutoff, w = normal_scale
    spec_params: vec4<f32>,   // rgb = linear specular_color, w = specular_factor
    sheen_params: vec4<f32>,  // rgb = linear sheen_color (tint * weight), w = sheen_roughness
    irid_params: vec4<f32>,   // x = iridescence, y = iridescence_ior, z = thickness_nm, w = dispersion
    aniso_params: vec4<f32>,  // x = anisotropy, y = cos(rot), z = sin(rot), w = tex_flags (bit0: emissive, bit1: aniso)
    volume_params: vec4<f32>, // rgb = linear absorption_color, w = optical_depth
    proc_meta: vec4<f32>,     // x = proc_kind (0..12), y = scale, z = detail_or_stretch, w = bump_strength
    proc_extra: vec4<f32>,    // rgb = linear secondary_color, w = roughness_variation / puddle_threshold
    proc_extra2: vec4<f32>,   // x = direction_angle / puddle_roughness, yzw = pad
};

@group(0) @binding(0) var<uniform> cam: CameraUniform;
@group(0) @binding(1) var<storage, read> lights: array<GpuLight>;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(0) @binding(4) var opaque_scene_tex: texture_2d<f32>;
@group(0) @binding(5) var opaque_sampler: sampler;
@group(0) @binding(6) var spot_shadow_map: texture_depth_2d;
@group(0) @binding(7) var hdri_tex: texture_2d<f32>;
@group(0) @binding(8) var hdri_sampler: sampler;

@group(1) @binding(0) var<uniform> model: ModelUniform;

@group(2) @binding(0) var<uniform> mat: MaterialUniform;
@group(2) @binding(1) var albedo_tex: texture_2d<f32>;
@group(2) @binding(2) var normal_tex: texture_2d<f32>;
@group(2) @binding(3) var mr_tex: texture_2d<f32>;
@group(2) @binding(4) var mat_sampler: sampler;
@group(2) @binding(5) var emissive_tex: texture_2d<f32>;
@group(2) @binding(6) var aniso_tex: texture_2d<f32>;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) vert_color: vec4<f32>,
    @location(5) shadow_pos: vec4<f32>,
    @location(6) shadow_pos_near: vec4<f32>,
    @location(7) local_pos: vec3<f32>,
};

const PI: f32 = 3.14159265359;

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

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let world_p = model.model * vec4<f32>(in.position, 1.0);
    out.world_pos = world_p.xyz;
    out.clip_pos = cam.view_proj * world_p;
    out.world_normal = safe_normalize((model.normal_mat * vec4<f32>(in.normal, 0.0)).xyz, vec3<f32>(0.0, 1.0, 0.0));
    let wt = safe_normalize((model.model * vec4<f32>(in.tangent.xyz, 0.0)).xyz, vec3<f32>(1.0, 0.0, 0.0));
    out.world_tangent = vec4<f32>(wt, select(1.0, in.tangent.w, is_finite_f32(in.tangent.w)));
    out.uv = in.uv;
    out.vert_color = in.color;
    out.shadow_pos = cam.light_view_proj * vec4<f32>(world_p.xyz + out.world_normal * 0.012, 1.0);
    out.shadow_pos_near = cam.light_view_proj_near * vec4<f32>(world_p.xyz + out.world_normal * 0.0035, 1.0);
    out.local_pos = in.position;
    return out;
}

fn distribution_ggx(n: vec3<f32>, h: vec3<f32>, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let ndoth = max(dot(n, h), 0.0);
    let ndoth2 = ndoth * ndoth;
    let denom = ndoth2 * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

// Khronos / Heitz / Burley Anisotropic GGX NDF & Height-Correlated Smith Visibility
fn distribution_ggx_aniso(ndoth: f32, tdoth: f32, bdoth: f32, at: f32, ab: f32) -> f32 {
    let a2 = at * ab;
    let f = vec3<f32>(ab * tdoth, at * bdoth, a2 * ndoth);
    let w2 = a2 / max(dot(f, f), 1e-8);
    return a2 * w2 * w2 / PI;
}

fn visibility_ggx_aniso(ndotv: f32, ndotl: f32, tdotv: f32, bdotv: f32, tdotl: f32, bdotl: f32, at: f32, ab: f32) -> f32 {
    let lv = ndotl * length(vec3<f32>(at * tdotv, ab * bdotv, ndotv));
    let ll = ndotv * length(vec3<f32>(at * tdotl, ab * bdotl, ndotl));
    return 0.5 / max(lv + ll, 1e-5);
}

// Filament bent-normal anisotropic reflection vector for IBL
fn aniso_bent_reflect(v: vec3<f32>, n: vec3<f32>, ab_dir: vec3<f32>, aniso: f32, roughness: f32) -> vec3<f32> {
    if (aniso <= 0.001) {
        return safe_normalize(reflect(-v, n), n);
    }
    let aniso_t = safe_normalize(cross(ab_dir, v), n);
    let bent_n = safe_normalize(cross(aniso_t, ab_dir), n);
    let bent = safe_normalize(mix(n, bent_n, aniso * clamp(5.0 * roughness, 0.0, 1.0) * 0.5), n);
    return safe_normalize(reflect(-v, bent), n);
}

// Belcour & Barla (SIGGRAPH 2017) analytical thin-film Airy interference (KHR_materials_iridescence)
fn eval_irid_sensitivity(opd: f32, shift: vec3<f32>) -> vec3<f32> {
    let phase = 2.0 * PI * opd * 1e-9;
    let val = vec3<f32>(5.4856e-13, 4.4201e-13, 5.2481e-13);
    let pos = vec3<f32>(1.6810e+06, 1.7953e+06, 2.2084e+06);
    let v_var = vec3<f32>(4.3278e+09, 9.3046e+09, 6.6121e+09);
    var xyz = val * sqrt(2.0 * PI * v_var) * cos(pos * phase + shift) * exp(-v_var * phase * phase);
    xyz.x += 9.7470e-14 * sqrt(2.0 * PI * 4.5282e+09) * cos(2.2399e+06 * phase + shift.x) * exp(-4.5282e+09 * phase * phase);
    xyz /= 1.0685e-7;
    let xyz_to_rgb = mat3x3<f32>(
        vec3<f32>( 3.2404542, -0.9692660,  0.0556434),
        vec3<f32>(-1.5371385,  1.8760108, -0.2040259),
        vec3<f32>(-0.4985314,  0.0415560,  1.0572252),
    );
    return xyz_to_rgb * xyz;
}

fn eval_iridescence(outside_ior: f32, eta2: f32, cos_theta1: f32, thin_film_thickness: f32, base_f0: vec3<f32>) -> vec3<f32> {
    let irid_ior = mix(outside_ior, eta2, smoothstep(0.0, 30.0, thin_film_thickness));
    let sin2_t2 = (outside_ior / max(irid_ior, 1.0)) * (outside_ior / max(irid_ior, 1.0)) * (1.0 - cos_theta1 * cos_theta1);
    let cos_t2_sq = 1.0 - sin2_t2;
    if (cos_t2_sq < 0.0) {
        return vec3<f32>(1.0);
    }
    let cos_t2 = sqrt(cos_t2_sq);
    let r0 = pow((irid_ior - outside_ior) / max(irid_ior + outside_ior, 1e-4), 2.0);
    let r12 = r0 + (1.0 - r0) * pow(clamp(1.0 - cos_theta1, 0.0, 1.0), 5.0);
    let t121 = 1.0 - r12;
    let phi12 = select(0.0, PI, irid_ior < outside_ior);
    let phi21 = PI - phi12;

    let base_ior = (vec3<f32>(1.0) + sqrt(clamp(base_f0, vec3<f32>(0.0), vec3<f32>(0.999))))
                 / max(vec3<f32>(1.0) - sqrt(clamp(base_f0, vec3<f32>(0.0), vec3<f32>(0.999))), vec3<f32>(1e-4));
    let r1 = pow((base_ior - vec3<f32>(irid_ior)) / max(base_ior + vec3<f32>(irid_ior), vec3<f32>(1e-4)), vec3<f32>(2.0));
    let r23 = r1 + (vec3<f32>(1.0) - r1) * pow(clamp(1.0 - cos_t2, 0.0, 1.0), 5.0);
    let phi23 = select(vec3<f32>(0.0), vec3<f32>(PI), base_ior < vec3<f32>(irid_ior));

    let opd = 2.0 * irid_ior * thin_film_thickness * cos_t2;
    let phi = vec3<f32>(phi21) + phi23;
    let r123 = clamp(vec3<f32>(r12) * r23, vec3<f32>(1e-5), vec3<f32>(0.9999));
    let r123_sqrt = sqrt(r123);
    let rs = (vec3<f32>(t121 * t121) * r23) / max(vec3<f32>(1.0) - r123, vec3<f32>(1e-4));

    var c0 = vec3<f32>(r12) + rs;
    var i_col = c0;
    var cm = rs - vec3<f32>(t121);
    for (var m = 1; m <= 2; m++) {
        cm *= r123_sqrt;
        let sm = 2.0 * eval_irid_sensitivity(f32(m) * opd, f32(m) * phi);
        i_col += cm * sm;
    }
    return clamp(i_col, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn geometry_schlick_ggx(ndotv: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    return ndotv / max(ndotv * (1.0 - k) + k, 1e-6);
}

fn geometry_smith(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, roughness: f32) -> f32 {
    let ndotv = max(dot(n, v), 0.0);
    let ndotl = max(dot(n, l), 0.0);
    return geometry_schlick_ggx(ndotv, roughness) * geometry_schlick_ggx(ndotl, roughness);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_schlick_f90(cos_theta: f32, f0: vec3<f32>, f90: vec3<f32>) -> vec3<f32> {
    return f0 + (f90 - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    return f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

// Turquin (2019) / Kulla-Conty Multi-Scattering GGX energy compensation
fn ggx_multiscatter_comp(ndotv: f32, roughness: f32, f0: vec3<f32>) -> vec3<f32> {
    let r = clamp(roughness, 0.04, 1.0);
    let ess = clamp(1.0 - r * r * 0.44 * (1.0 - 0.5 * clamp(ndotv, 0.0, 1.0)), 0.32, 1.0);
    let ems = 1.0 - ess;
    let favg = f0 + (vec3<f32>(1.0) - f0) * (1.0 / 21.0);
    return vec3<f32>(1.0) + favg * (ems / max(ess, 0.30));
}

// Estevez & Kulla (SIGGRAPH 2017) Charlie microfiber sheen NDF & directional albedo
fn charlie_sheen_albedo(mu: f32, alpha: f32) -> f32 {
    let c = clamp(mu, 0.0, 1.0);
    let g = pow(1.0 - c, 2.5);
    return clamp(0.14 + 0.16 * alpha + (0.52 - 0.20 * alpha) * g, 0.0, 0.90);
}

fn eval_charlie_sheen(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, sheen_col: vec3<f32>, sheen_rough: f32) -> vec3<f32> {
    let max_c = max(sheen_col.r, max(sheen_col.g, sheen_col.b));
    if (max_c <= 0.001) {
        return vec3<f32>(0.0);
    }
    let ndotl = max(dot(n, l), 0.0);
    let ndotv = max(dot(n, v), 0.001);
    if (ndotl <= 1e-4) {
        return vec3<f32>(0.0);
    }
    let h = safe_normalize(v + l, n);
    let ndoth = clamp(dot(n, h), 0.0, 1.0);
    let r = clamp(sheen_rough, 0.07, 1.0);
    let alpha = clamp(r * r, 0.05, 1.0);
    let inv_a = 1.0 / alpha;
    let sin2h = max(1.0 - ndoth * ndoth, 0.0078125);
    let d_charlie = (2.0 + inv_a) * pow(sin2h, inv_a * 0.5) / (2.0 * PI);
    let vis = 1.0 / max(4.0 * (ndotl + ndotv - ndotl * ndotv), 0.15);
    return sheen_col * min(d_charlie * vis, 8.0);
}

fn sample_sky_ibl(dir: vec3<f32>, roughness: f32) -> vec3<f32> {
    let d = safe_normalize(dir, vec3<f32>(0.0, 1.0, 0.0));
    let y = clamp(d.y, -1.0, 1.0);
    let r = clamp(roughness, 0.04, 1.0);
    if (cam.sun_dir_color.w > 0.5) {
        let u = fract(atan2(d.z, d.x) / (2.0 * PI) + 0.5);
        let v = clamp(acos(y) / PI, 0.0, 1.0);
        let lod = clamp(r * cam.sun_dir_color.w, 0.0, cam.sun_dir_color.w);
        return sanitize_radiance(textureSampleLevel(hdri_tex, hdri_sampler, vec2<f32>(u, v), lod).rgb);
    }
    let sky_model = u32(cam.sky_horizon.w + 0.5);

    if (sky_model == 4u) {
        // BlackStudio: controlled dark backdrop with minimal floor bounce
        return sanitize_radiance(cam.ground_color.rgb * 0.04);
    }

    if (sky_model == 2u) {
        // StudioSoftboxDome: dark charcoal cyc + 3 roughness-broadened studio softbox reflection panels
        let cyc = mix(max(cam.ground_color.rgb, vec3<f32>(0.03, 0.035, 0.04)), max(cam.sky_horizon.rgb, vec3<f32>(0.08, 0.085, 0.10)), smoothstep(-0.25, 0.55, y));
        let soft = mix(0.08, 0.42, r);
        let gain = mix(1.0, 0.42, r * r);
        let top_bank = smoothstep(0.66 - soft, 0.80, y) * smoothstep(0.58 + soft, 0.40, abs(d.x)) * smoothstep(0.42 + soft, 0.24, abs(d.z));
        let key_strip = smoothstep(0.50 - soft, 0.68, d.x) * smoothstep(0.52 + soft, 0.22, abs(d.z - 0.30)) * smoothstep(-0.08 - soft * 0.5, 0.12, y) * smoothstep(0.78 + soft * 0.5, 0.54, y);
        let rim_strip = smoothstep(0.48 - soft, 0.68, -d.x) * smoothstep(0.55 + soft, 0.26, abs(d.z + 0.25)) * smoothstep(-0.04 - soft * 0.5, 0.16, y) * smoothstep(0.74 + soft * 0.5, 0.50, y);
        var col = cyc;
        col += vec3<f32>(4.6, 4.45, 4.2) * top_bank * gain;
        col += vec3<f32>(4.2, 3.75, 3.15) * key_strip * gain;
        col += vec3<f32>(2.5, 3.1, 4.0) * rim_strip * gain;
        return sanitize_radiance(col);
    }

    if (sky_model == 3u) {
        // NightCityGlow: midnight zenith + cyan/magenta/amber urban neon skyline glow
        let upper = mix(cam.sky_horizon.rgb, cam.sky_zenith.rgb, pow(max(y, 0.0), 0.55));
        let lower = mix(cam.sky_horizon.rgb * 0.4, cam.ground_color.rgb, clamp(-y * 2.5, 0.0, 1.0));
        var col = select(lower, upper, y >= 0.0);
        let band = exp(-abs(y - 0.05) * mix(9.5, 3.2, r));
        let gain = mix(1.0, 0.55, r);
        col += vec3<f32>(0.15, 1.85, 2.65) * smoothstep(-0.15, 0.7, d.x) * band * gain;
        col += vec3<f32>(2.45, 0.22, 1.55) * smoothstep(-0.15, 0.7, -d.x) * band * gain;
        col += vec3<f32>(2.2, 1.15, 0.25) * smoothstep(0.1, 0.85, -d.z) * band * gain * 0.7;
        return sanitize_radiance(col);
    }

    let sky_t = pow(max(y, 0.0), select(0.55, 0.45, sky_model == 1u));
    let upper = mix(cam.sky_horizon.rgb, cam.sky_zenith.rgb, sky_t);
    let lower = mix(cam.sky_horizon.rgb * 0.55, cam.ground_color.rgb, clamp(-y * 2.0, 0.0, 1.0));
    var col = select(lower, upper, y >= 0.0);
    let sun_dir = safe_normalize(cam.sun_dir_color.xyz, vec3<f32>(0.0, 1.0, 0.0));
    let sun_dot = max(dot(d, sun_dir), 0.0);
    let spec_pow = mix(128.0, 4.0, r * r);
    let sun_boost = select(1.0, 1.8, sky_model == 1u);
    if (sky_model == 1u) {
        col += vec3<f32>(0.42, 0.24, 0.12) * exp(-abs(y) * 6.0) * pow(sun_dot, 3.0);
    }
    col += vec3<f32>(1.0, 0.96, 0.90) * pow(sun_dot, spec_pow) * mix(1.4, 0.15, r) * sun_boost;
    return sanitize_radiance(col);
}

// 2-Cascade Contact-Hardening PCSS (Fernando 2005) over 4096x2048 side-by-side shadow atlas:
// IGN-dithered Cascade 0 (near hero, left half) -> Cascade 1 (far world, right half) transition,
// 8-tap Vogel blocker search + variable penumbra + 12-tap Vogel Disk PCF in strict uniform control flow.
fn sample_shadow_pcss(shadow_pos_near: vec4<f32>, shadow_pos: vec4<f32>, frag_xy: vec2<f32>) -> f32 {
    let noise = fract(52.9829189 * fract(dot(frag_xy, vec2<f32>(0.06711056, 0.00583715))));
    let base_angle = noise * 6.2831853;

    let p0 = shadow_pos_near.xyz / max(abs(shadow_pos_near.w), 1e-6);
    let uv0 = vec2<f32>(p0.x * 0.5 + 0.5, -p0.y * 0.5 + 0.5);
    let near_edge = min(min(uv0.x, 1.0 - uv0.x), min(uv0.y, 1.0 - uv0.y));
    let use_near = near_edge > (0.03 + noise * 0.10) && p0.z >= 0.0 && p0.z <= 1.0;

    let p1 = shadow_pos.xyz / max(abs(shadow_pos.w), 1e-6);
    let uv1 = vec2<f32>(p1.x * 0.5 + 0.5, -p1.y * 0.5 + 0.5);
    let far_in =
        step(0.002, uv1.x) * step(uv1.x, 0.998)
        * step(0.002, uv1.y) * step(uv1.y, 0.998)
        * step(0.0, p1.z) * step(p1.z, 1.0);

    let in_bounds = select(far_in, 1.0, use_near);
    let u_min = select(0.5005, 0.0005, use_near);
    let u_max = select(0.9995, 0.4995, use_near);
    let active_u = select(0.5 + uv1.x * 0.5, uv0.x * 0.5, use_near);
    let active_v = select(uv1.y, uv0.y, use_near);
    let active_z = select(p1.z, p0.z, use_near);
    let clamped_uv = vec2<f32>(clamp(active_u, u_min, u_max), clamp(active_v, 0.001, 0.999));
    let depth = clamp(active_z - select(0.0012, 0.0006, use_near), 0.0, 1.0);

    let map_dims = vec2<i32>(textureDimensions(shadow_map));
    let max_coord = max(map_dims - vec2<i32>(1, 1), vec2<i32>(0, 0));
    let texel = 1.0 / max(f32(map_dims.y), 256.0);
    let atlas_scale = vec2<f32>(0.5, 1.0);

    let search_r = texel * 7.5;
    var blocker_sum = 0.0;
    var blocker_cnt = 0.0;
    for (var b = 0; b < 8; b++) {
        let br = sqrt((f32(b) + 0.5) / 8.0) * search_r;
        let bt = f32(b) * 2.39996323 + base_angle;
        let boff = vec2<f32>(cos(bt), sin(bt)) * br * atlas_scale;
        let buv = vec2<f32>(clamp(clamped_uv.x + boff.x, u_min, u_max), clamp(clamped_uv.y + boff.y, 0.001, 0.999));
        let bc = clamp(vec2<i32>(buv * vec2<f32>(map_dims)), vec2<i32>(0, 0), max_coord);
        let bd = textureLoad(shadow_map, bc, 0);
        if (bd < depth) {
            blocker_sum += bd;
            blocker_cnt += 1.0;
        }
    }

    let avg_blocker = select(depth, blocker_sum / max(blocker_cnt, 1.0), blocker_cnt > 0.5);
    let penumbra_texels = clamp(0.85 + max(depth - avg_blocker, 0.0) * 130.0, 0.85, 10.5);
    let radius = texel * penumbra_texels;

    var vis = 0.0;
    for (var i = 0; i < 12; i++) {
        let r = sqrt((f32(i) + 0.5) / 12.0) * radius;
        let theta = f32(i) * 2.39996323 + base_angle + 1.1999816;
        let off = vec2<f32>(cos(theta), sin(theta)) * r * atlas_scale;
        let suv = vec2<f32>(clamp(clamped_uv.x + off.x, u_min, u_max), clamp(clamped_uv.y + off.y, 0.001, 0.999));
        vis += textureSampleCompare(shadow_map, shadow_sampler, suv, depth);
    }
    let pcss = select(1.0, vis / 12.0, blocker_cnt > 0.5);
    return mix(1.0, pcss, in_bounds);
}

// Perspective Spot-Light 8-tap IGN-rotated Vogel Disk PCF (strict uniform control flow).
fn sample_spot_shadow_pcf8(world_pos: vec3<f32>, n: vec3<f32>, frag_xy: vec2<f32>) -> f32 {
    if (cam.spot_shadow_params.w <= 0.5) {
        return 1.0;
    }
    let spot_idx = u32(cam.spot_shadow_params.x + 0.5);
    let to_spot = lights[spot_idx].pos_kind.xyz - world_pos;
    let spot_dist = max(length(to_spot), 0.05);
    let l_spot = to_spot / spot_dist;
    let cos_t = clamp(dot(n, l_spot), 0.0, 1.0);
    let slope = sqrt(max(1.0 - cos_t * cos_t, 0.0));
    let normal_off = clamp(spot_dist * 0.006, 0.004, 0.08) * (0.35 + slope * 0.65);

    let clip = cam.spot_shadow_view_proj * vec4<f32>(world_pos + n * normal_off, 1.0);
    let ndc = clip.xyz / max(abs(clip.w), 1e-4);
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    let in_bounds =
        step(1e-4, clip.w)
        * step(0.002, uv.x) * step(uv.x, 0.998)
        * step(0.002, uv.y) * step(uv.y, 0.998)
        * step(0.0, ndc.z) * step(ndc.z, 1.0);

    let depth_bias = cam.spot_shadow_params.y * (0.4 + (1.0 - cos_t) * 1.6);
    let ref_depth = clamp(ndc.z - depth_bias, 0.0, 1.0);
    let noise = fract(52.9829189 * fract(dot(frag_xy, vec2<f32>(0.06711056, 0.00583715))));
    let base_angle = noise * 6.2831853;
    let radius = cam.spot_shadow_params.z * 2.2;

    var sum = 0.0;
    for (var k = 0; k < 8; k++) {
        let r = sqrt((f32(k) + 0.5) / 8.0) * radius;
        let theta = f32(k) * 2.39996323 + base_angle;
        let suv = clamp(uv + vec2<f32>(cos(theta), sin(theta)) * r, vec2<f32>(0.001), vec2<f32>(0.999));
        sum += textureSampleCompare(spot_shadow_map, shadow_sampler, suv, ref_depth);
    }
    return mix(1.0, sum * 0.125, in_bounds);
}

// Blender 5.3.1 calibrated 25-stop AgX Punchy tone mapping + exact IEC 61966-2-1 sRGB EOTF
fn agx_curve_1d_scalar(x25_in: f32) -> f32 {
    var tbl = array<f32, 23>(
        0.00000, 0.00814, 0.01773, 0.02914, 0.04354, 0.06090, 0.07903, 0.10555,
        0.13984, 0.18287, 0.23837, 0.31058, 0.40412, 0.51161, 0.61686, 0.70833,
        0.78577, 0.84625, 0.89479, 0.93620, 0.96856, 0.99790, 1.00000,
    );
    let u = clamp(x25_in * 32.0, 0.0, 22.0);
    let i0 = min(u32(u), 21u);
    let f = u - f32(i0);
    return mix(tbl[i0], tbl[i0 + 1u], f);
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
    var v = max(agx_mat * max(sanitize_radiance(val_in), vec3<f32>(1e-6)), vec3<f32>(1e-6));
    var x25 = clamp((log2(v) + 12.47393) / 25.0, vec3<f32>(0.0), vec3<f32>(1.0));
    if (punchy) {
        let sh_e = 0.3930;
        let t = clamp((vec3<f32>(sh_e) - x25) / sh_e, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = clamp(x25 - 1.7115 * pow(t, vec3<f32>(2.1950)) * x25, vec3<f32>(0.0), vec3<f32>(1.0));
        x25 = pow(max(x25, vec3<f32>(0.0)), vec3<f32>(1.0937));
    }
    let y = vec3<f32>(agx_curve_1d_scalar(x25.r), agx_curve_1d_scalar(x25.g), agx_curve_1d_scalar(x25.b));
    let y_lin = pow(max(y, vec3<f32>(0.0)), vec3<f32>(2.4));
    return clamp(sanitize_vec3(agx_outset * y_lin), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn apply_tone_map(val_in: vec3<f32>, tm_mode: u32) -> vec3<f32> {
    if (tm_mode == 0u) {
        return agx_tonemap(val_in, true);
    }
    if (tm_mode == 1u) {
        return agx_tonemap(val_in, false);
    }
    let x = sanitize_radiance(val_in);
    if (tm_mode == 2u) {
        return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return clamp(x / (x + vec3<f32>(1.0)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb_ch(c_in: f32) -> f32 {
    let c = clamp(sanitize_f32(c_in, 0.0), 0.0, 1.0);
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, 12.92 * c, c <= 0.0031308);
}

fn linear_to_srgb(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(linear_to_srgb_ch(v.r), linear_to_srgb_ch(v.g), linear_to_srgb_ch(v.b));
}

fn srgb_to_linear_ch(c_in: f32) -> f32 {
    let c = clamp(sanitize_f32(c_in, 0.0), 0.0, 1.0);
    return select(pow((c + 0.055) / 1.055, 2.4), c / 12.92, c <= 0.04045);
}

fn srgb_to_linear(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(srgb_to_linear_ch(v.r), srgb_to_linear_ch(v.g), srgb_to_linear_ch(v.b));
}

// Returns vec4(in_scatter_hdr.rgb, transmittance) for analytical height fog + Henyey-Greenstein sun scatter.
fn compute_height_fog(world_pos: vec3<f32>) -> vec4<f32> {
    let density = max(sanitize_f32(cam.fog_params.x, 0.0), 0.0);
    if (density <= 1e-5) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let to_surf = world_pos - cam.camera_pos.xyz;
    let dist = length(to_surf);
    if (dist <= 1e-4) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let ray_dir = to_surf / dist;
    let k = max(sanitize_f32(cam.fog_params.y, 0.0), 0.0);
    let y0 = max(cam.camera_pos.y, 0.0);
    let y1 = max(world_pos.y, 0.0);
    let kdy = k * (y1 - y0);
    let avg_exp = select(
        exp(-k * 0.5 * (y0 + y1)),
        (exp(-k * y0) - exp(-k * y1)) / select(1e-4, kdy, abs(kdy) > 1e-4),
        abs(kdy) > 1e-3,
    );
    let tau = clamp(density * dist * max(avg_exp, 0.0), 0.0, 12.0);
    let transmittance = exp(-tau);

    let g = clamp(sanitize_f32(cam.fog_params.z, 0.5), -0.9, 0.9);
    let sun_dir = safe_normalize(cam.sun_dir_color.xyz, vec3<f32>(0.0, 1.0, 0.0));
    let cos_t = clamp(dot(ray_dir, sun_dir), -1.0, 1.0);
    let denom = max(1.0 + g * g - 2.0 * g * cos_t, 0.05);
    let hg = min((1.0 - g * g) / (4.0 * PI * pow(denom, 1.5)), 4.0);
    let fog_alb = max(sanitize_vec3(cam.fog_albedo.rgb), vec3<f32>(0.0));
    let sky_scatter = sample_sky_ibl(ray_dir, 0.85) * max(cam.params.y, 0.15);
    let sun_scatter = vec3<f32>(1.0, 0.95, 0.88) * hg * 0.65;
    let in_scatter = sanitize_radiance((sky_scatter + sun_scatter) * fog_alb);
    return vec4<f32>(in_scatter, transmittance);
}

fn apply_height_fog(hdr_in: vec3<f32>, world_pos: vec3<f32>) -> vec3<f32> {
    let fog = compute_height_fog(world_pos);
    return sanitize_radiance(hdr_in * fog.w + fog.xyz * (1.0 - fog.w));
}

fn project_refracted_uv(world_pos: vec3<f32>, refr_dir: vec3<f32>, v: vec3<f32>, refr_dist: f32) -> vec3<f32> {
    let refr_pt = world_pos + (refr_dir + v) * refr_dist;
    let clip = cam.view_proj * vec4<f32>(refr_pt, 1.0);
    if (clip.w <= 1e-4) {
        return vec3<f32>(0.5, 0.5, 0.0);
    }
    let ndc = clip.xy / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let edge_dist = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let fade = smoothstep(0.0, 0.06, edge_dist);
    return vec3<f32>(clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)), fade);
}

fn sample_opaque_blurred(uv: vec2<f32>, roughness: f32) -> vec3<f32> {
    let blur_r = roughness * roughness * 0.018;
    let c0 = srgb_to_linear(textureSampleLevel(opaque_scene_tex, opaque_sampler, uv, 0.0).rgb);
    if (blur_r <= 0.0004) {
        return c0;
    }
    let dims = vec2<f32>(max(textureDimensions(opaque_scene_tex), vec2<u32>(1u)));
    let ox = blur_r * (dims.y / dims.x);
    let oy = blur_r;
    let c1 = srgb_to_linear(textureSampleLevel(opaque_scene_tex, opaque_sampler, clamp(uv + vec2<f32>( ox,  oy), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
    let c2 = srgb_to_linear(textureSampleLevel(opaque_scene_tex, opaque_sampler, clamp(uv + vec2<f32>(-ox,  oy), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
    let c3 = srgb_to_linear(textureSampleLevel(opaque_scene_tex, opaque_sampler, clamp(uv + vec2<f32>( ox, -oy), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
    let c4 = srgb_to_linear(textureSampleLevel(opaque_scene_tex, opaque_sampler, clamp(uv + vec2<f32>(-ox, -oy), vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb);
    return c0 * 0.28 + (c1 + c2 + c3 + c4) * 0.18;
}

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let mode = u32(cam.params.x + 0.5);

    // Flip interpolated normal accurately for double-sided backfaces
    var n = safe_normalize(in.world_normal, vec3<f32>(0.0, 1.0, 0.0));
    if (!front_facing) {
        n = -n;
    }

    // Build orthonormal tangent frame for normal mapping & KHR_materials_anisotropy
    let normal_scale = max(sanitize_f32(mat.khr_flags.w, 1.0), 0.0);
    let up_axis = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.y) < 0.99);
    let fallback_t = safe_normalize(cross(up_axis, n), vec3<f32>(1.0, 0.0, 0.0));
    var t_frame = safe_normalize(in.world_tangent.xyz - n * dot(n, in.world_tangent.xyz), fallback_t);
    var b_frame = safe_normalize(cross(n, t_frame), vec3<f32>(0.0, 0.0, 1.0)) * in.world_tangent.w;
    if (mat.extra.z > 0.5) {
        var map_n = textureSample(normal_tex, mat_sampler, in.uv).xyz * 2.0 - 1.0;
        map_n.x *= normal_scale;
        map_n.y *= normal_scale;
        n = safe_normalize(t_frame * map_n.x + b_frame * map_n.y + n * map_n.z, n);
        t_frame = safe_normalize(t_frame - n * dot(n, t_frame), fallback_t);
        b_frame = safe_normalize(cross(n, t_frame), vec3<f32>(0.0, 0.0, 1.0)) * in.world_tangent.w;
    }

    let vc_lin = clamp(sanitize_vec3(in.vert_color.rgb), vec3<f32>(0.0), vec3<f32>(1.0));
    var albedo_alpha = clamp(sanitize_f32(mat.base_color.a, 1.0) * sanitize_f32(in.vert_color.a, 1.0), 0.0, 1.0);
    var albedo = srgb_to_linear(max(sanitize_vec3(mat.base_color.rgb), vec3<f32>(0.0))) * vc_lin;
    if (mat.extra.y > 0.5) {
        let tex_s = textureSample(albedo_tex, mat_sampler, in.uv);
        albedo *= sanitize_radiance(tex_s.rgb);
        albedo_alpha *= clamp(sanitize_f32(tex_s.a, 1.0), 0.0, 1.0);
    }

    // Uniform-control-flow 2-Cascade CSM & Perspective Spot shadow evaluations BEFORE any per-fragment alpha-mask discard
    let shadow_vis = sample_shadow_pcss(in.shadow_pos_near, in.shadow_pos, in.clip_pos.xy);
    let spot_shadow_vis = sample_spot_shadow_pcf8(in.world_pos, n, in.clip_pos.xy);

    let alpha_mode = u32(mat.khr_flags.y + 0.5);
    if (alpha_mode == 1u && albedo_alpha < mat.khr_flags.z) {
        discard;
    }

    // Mode 4: Exact EntityId channel (no lighting / no tonemap)
    if (mode == 4u) {
        return vec4<f32>(model.entity_meta.rgb, 1.0);
    }

    // Mode 2: World Normals channel
    if (mode == 2u) {
        return vec4<f32>(n * 0.5 + 0.5, 1.0);
    }

    // Mode 3: Linearized Depth channel
    if (mode == 3u) {
        let dist = length(in.world_pos - cam.camera_pos.xyz);
        let d = clamp(1.0 - dist / 25.0, 0.0, 1.0);
        return vec4<f32>(d, d, d, 1.0);
    }

    let aniso_tex_flags = u32(max(sanitize_f32(mat.aniso_params.w, 0.0), 0.0) + 0.5);
    var emissive_col = sanitize_radiance(mat.emissive.rgb);
    if ((aniso_tex_flags & 1u) != 0u) {
        emissive_col *= sanitize_radiance(textureSample(emissive_tex, mat_sampler, in.uv).rgb);
    }

    // Mode 5 (Unlit viewport) or KHR_materials_unlit material bypass
    if (mode == 5u || mat.khr_flags.x > 0.5) {
        let unlit_hdr = sanitize_radiance(albedo + emissive_col);
        return vec4<f32>(linear_to_srgb(clamp(unlit_hdr, vec3<f32>(0.0), vec3<f32>(1.0))), select(1.0, albedo_alpha, alpha_mode == 2u));
    }

    var metallic = clamp(sanitize_f32(mat.pbr_params.x, 0.0), 0.0, 1.0);
    var roughness = clamp(sanitize_f32(mat.pbr_params.y, 0.5), 0.04, 1.0);
    var clearcoat = clamp(sanitize_f32(mat.pbr_params.z, 0.0), 0.0, 1.0);
    if (mat.proc_meta.x > 0.5) {
        let ps = eval_procedural_surface_raw(
            albedo,
            roughness,
            clearcoat,
            mat.proc_meta,
            mat.proc_extra,
            mat.proc_extra2.x,
            in.world_pos,
            in.local_pos,
            n,
            true,
        );
        albedo = sanitize_radiance(ps.albedo);
        roughness = clamp(ps.roughness, 0.04, 1.0);
        clearcoat = clamp(ps.clearcoat, 0.0, 1.0);
        n = safe_normalize(ps.normal, n);
        t_frame = safe_normalize(t_frame - n * dot(n, t_frame), fallback_t);
        b_frame = safe_normalize(cross(n, t_frame), vec3<f32>(0.0, 0.0, 1.0)) * in.world_tangent.w;
    }
    var ao = 1.0;
    if (mat.extra.w > 0.5) {
        let mr = textureSample(mr_tex, mat_sampler, in.uv);
        if ((aniso_tex_flags & 4u) != 0u) {
            ao = clamp(sanitize_f32(mr.r, 1.0), 0.0, 1.0);
        }
        roughness = clamp(roughness * sanitize_f32(mr.g, 1.0), 0.04, 1.0);
        metallic = clamp(metallic * sanitize_f32(mr.b, 1.0), 0.0, 1.0);
    }

    let v = safe_normalize(cam.camera_pos.xyz - in.world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let ndotv = max(dot(n, v), 0.001);
    var anisotropy = clamp(sanitize_f32(mat.aniso_params.x, 0.0), 0.0, 1.0);
    var ax_dir = vec2<f32>(mat.aniso_params.y, mat.aniso_params.z);
    if ((aniso_tex_flags & 2u) != 0u) {
        let aniso_s = textureSample(aniso_tex, mat_sampler, in.uv);
        anisotropy = clamp(anisotropy * sanitize_f32(aniso_s.b, 1.0), 0.0, 1.0);
        let tv = aniso_s.rg * 2.0 - vec2<f32>(1.0);
        let tv_len = length(tv);
        if (tv_len > 1e-4) {
            let td = tv / tv_len;
            ax_dir = vec2<f32>(
                td.x * ax_dir.x - td.y * ax_dir.y,
                td.x * ax_dir.y + td.y * ax_dir.x,
            );
        }
    }
    let a_t = safe_normalize(t_frame * ax_dir.x + b_frame * ax_dir.y, t_frame);
    let a_b = safe_normalize(cross(n, a_t), b_frame);
    let r_vec = aniso_bent_reflect(v, n, a_b, anisotropy, roughness);
    let r_iso = safe_normalize(reflect(-v, n), n);

    let ior = max(sanitize_f32(mat.extra.x, 1.5), 1.01);
    let f0_ior = pow((ior - 1.0) / (ior + 1.0), 2.0);
    let spec_factor = clamp(sanitize_f32(mat.spec_params.w, 1.0), 0.0, 1.0);
    let dielectric_f0 = min(vec3<f32>(f0_ior) * max(mat.spec_params.rgb, vec3<f32>(0.0)), vec3<f32>(1.0)) * spec_factor;
    let f0 = mix(dielectric_f0, albedo, metallic);
    let f90 = mix(vec3<f32>(spec_factor), vec3<f32>(1.0), metallic);
    let irid_fac = clamp(sanitize_f32(mat.irid_params.x, 0.0), 0.0, 1.0);
    let irid_ior = clamp(sanitize_f32(mat.irid_params.y, 1.3), 1.0, 3.0);
    let irid_thick = max(sanitize_f32(mat.irid_params.z, 400.0), 0.0);
    let eff_f0 = select(f0, mix(f0, eval_iridescence(1.0, irid_ior, ndotv, irid_thick, f0), irid_fac), irid_fac > 0.001);
    let ms_comp = ggx_multiscatter_comp(ndotv, roughness, eff_f0);

    let cc_rough = clamp(sanitize_f32(mat.pbr_params.w, 0.1), 0.04, 1.0);
    let coat_atten = 1.0 - clearcoat * fresnel_schlick(ndotv, vec3<f32>(0.04)).x;

    let sheen_col = max(mat.sheen_params.rgb, vec3<f32>(0.0));
    let sheen_rough = clamp(sanitize_f32(mat.sheen_params.w, 0.5), 0.07, 1.0);
    let max_sheen = max(sheen_col.r, max(sheen_col.g, sheen_col.b));
    let sheen_albedo_v = select(0.0, charlie_sheen_albedo(ndotv, clamp(sheen_rough * sheen_rough, 0.05, 1.0)), max_sheen > 0.001);
    let sheen_scale = clamp(1.0 - max_sheen * sheen_albedo_v, 0.05, 1.0);

    let light_count = u32(cam.sky_zenith.w + 0.5);
    let transmission = clamp(sanitize_f32(mat.emissive.w, 0.0), 0.0, 1.0) * (1.0 - metallic);
    var lo_diff = vec3<f32>(0.0);
    var lo_spec = vec3<f32>(0.0);

    for (var i = 0u; i < light_count; i++) {
        let light = lights[i];
        if (light.spot_params.w < 0.5) {
            continue;
        }
        let kind = u32(light.pos_kind.w + 0.5);
        var l_dir = vec3<f32>(0.0, 1.0, 0.0);
        var l_spec = vec3<f32>(0.0, 1.0, 0.0);
        var radiance = sanitize_radiance(light.color_int.rgb * light.color_int.w);
        var vis = 1.0;
        var spec_rough = roughness;
        var spec_norm = 1.0;

        if (kind == 0u) {
            l_dir = safe_normalize(-light.dir_range.xyz, vec3<f32>(0.0, 1.0, 0.0));
            l_spec = l_dir;
            if (light.spot_params.z > 0.5) {
                vis = shadow_vis;
            }
        } else if (kind == 3u || kind == 4u) {
            // Physical RectArea (3) & DiskArea (4): oriented emitter front-side check,
            // Frostbite bounded solid-angle irradiance + Karis (2013) Representative Point specular.
            let l_pos = light.pos_kind.xyz;
            let l_n = safe_normalize(light.dir_range.xyz, vec3<f32>(0.0, -1.0, 0.0));
            let rel = in.world_pos - l_pos;
            let plane_d = dot(rel, l_n);
            if (plane_d <= 0.001) {
                continue;
            }
            let u_ax = light.area_u.xyz;
            let v_ax = light.area_v.xyz;
            let hw = max(light.area_u.w, 0.01);
            let hh = max(light.area_v.w, 0.01);
            let area = max(light.spot_params.y, 1e-4);

            // Closest point on emitter for diffuse solid-angle direction
            var du = dot(rel, u_ax);
            var dv = dot(rel, v_ax);
            if (kind == 3u) {
                du = clamp(du, -hw, hw);
                dv = clamp(dv, -hh, hh);
            } else {
                let rad_len = length(vec2<f32>(du, dv));
                if (rad_len > hw) {
                    let s = hw / rad_len;
                    du *= s;
                    dv *= s;
                }
            }
            let p_diff = l_pos + u_ax * du + v_ax * dv;
            let to_diff = p_diff - in.world_pos;
            let dist_d = max(length(to_diff), 0.05);
            l_dir = to_diff / dist_d;

            let cos_emit = max(dot(-l_dir, l_n), 0.0);
            if (cos_emit <= 1e-4) {
                continue;
            }
            let range = max(light.dir_range.w, 0.1);
            let r_att = clamp(1.0 - pow(dist_d / range, 4.0), 0.0, 1.0);
            let cos_half_spread = light.spot_params.x;
            let spread_att = select(
                1.0,
                smoothstep(cos_half_spread, min(cos_half_spread + 0.15, 0.999), cos_emit),
                cos_half_spread > -0.99,
            );
            let solid_angle = (area * cos_emit) / (dist_d * dist_d + area * 0.31830989);
            radiance *= solid_angle * (r_att * r_att) * spread_att;

            // Karis (2013) Representative Point intersection of reflection ray with emitter plane
            let r_dot_ln = dot(r_iso, l_n);
            var hit_p = l_pos + r_iso * dist_d;
            if (r_dot_ln < -1e-4) {
                let t_hit = max(dot(l_pos - in.world_pos, l_n) / r_dot_ln, 0.0);
                hit_p = in.world_pos + r_iso * t_hit;
            }
            let rel_s = hit_p - l_pos;
            var su = dot(rel_s, u_ax);
            var sv = dot(rel_s, v_ax);
            if (kind == 3u) {
                su = clamp(su, -hw, hw);
                sv = clamp(sv, -hh, hh);
            } else {
                let sl = length(vec2<f32>(su, sv));
                if (sl > hw) {
                    let s = hw / sl;
                    su *= s;
                    sv *= s;
                }
            }
            let p_spec = l_pos + u_ax * su + v_ax * sv;
            let to_spec = p_spec - in.world_pos;
            let dist_s = max(length(to_spec), 0.05);
            l_spec = to_spec / dist_s;
            let eq_r = sqrt(area * 0.31830989);
            let a_orig = max(roughness * roughness, 0.0016);
            let a_prime = clamp(a_orig + eq_r / (2.0 * dist_s), 0.0016, 1.0);
            spec_rough = sqrt(a_prime);
            let ratio = a_orig / a_prime;
            spec_norm = ratio * ratio;
        } else {
            let to_light = light.pos_kind.xyz - in.world_pos;
            let dist = length(to_light);
            l_dir = to_light / max(dist, 1e-4);
            l_spec = l_dir;
            let range = max(light.dir_range.w, 0.1);
            let atten = clamp(1.0 - pow(dist / range, 4.0), 0.0, 1.0);
            let smooth_atten = (atten * atten) / (dist * dist + 1.0);
            radiance *= smooth_atten;

            if (kind == 2u) {
                let spot_dir = safe_normalize(light.dir_range.xyz, vec3<f32>(0.0, -1.0, 0.0));
                let theta = dot(-l_dir, spot_dir);
                let eps = max(light.spot_params.x - light.spot_params.y, 1e-4);
                let cone = clamp((theta - light.spot_params.y) / eps, 0.0, 1.0);
                radiance *= cone * cone;
                if (cam.spot_shadow_params.w > 0.5 && i == u32(cam.spot_shadow_params.x + 0.5)) {
                    vis = spot_shadow_vis;
                }
            }
        }

        let ndotl = max(dot(n, l_dir), 0.0);
        let ndotl_s = max(dot(n, l_spec), 0.0);
        if (ndotl <= 0.0 && ndotl_s <= 0.0) {
            continue;
        }

        let h = safe_normalize(v + l_spec, n);
        let vdoth = max(dot(h, v), 0.0);
        let f_base = fresnel_schlick_f90(vdoth, f0, f90);
        let f = select(f_base, mix(f_base, eval_iridescence(1.0, irid_ior, vdoth, irid_thick, f0), irid_fac), irid_fac > 0.001);

        var spec = vec3<f32>(0.0);
        if (ndotl_s > 0.0) {
            if (anisotropy > 0.001) {
                let a_iso = max(spec_rough * spec_rough, 0.0016);
                let at = max(mix(a_iso, 1.0, anisotropy * anisotropy), 0.0016);
                let ab = a_iso;
                let d_aniso = distribution_ggx_aniso(max(dot(n, h), 0.0), dot(a_t, h), dot(a_b, h), at, ab);
                let vis_aniso = visibility_ggx_aniso(ndotv, ndotl_s, dot(a_t, v), dot(a_b, v), dot(a_t, l_spec), dot(a_b, l_spec), at, ab);
                spec = (d_aniso * vis_aniso * f) * ms_comp * spec_norm;
            } else {
                let ndf = distribution_ggx(n, h, spec_rough);
                let g = geometry_smith(n, v, l_spec, spec_rough);
                spec = ((ndf * g * f) / max(4.0 * ndotv * ndotl_s, 1e-5)) * ms_comp * spec_norm;
            }
        }
        let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic) * (1.0 - transmission);
        let sheen_l = eval_charlie_sheen(n, v, l_dir, sheen_col, sheen_rough);
        let diff_term = (kd * albedo / PI * sheen_scale + sheen_l) * ndotl;
        let spec_term = (spec * sheen_scale) * ndotl_s;
        var spec_contrib = spec_term * coat_atten * radiance * vis;

        // Clearcoat specular layer (attenuated base above)
        if (clearcoat > 0.01 && ndotl_s > 0.0) {
            let cc_d = distribution_ggx(n, h, cc_rough);
            let cc_g = geometry_smith(n, v, l_spec, cc_rough);
            let cc_f = fresnel_schlick(max(dot(h, v), 0.0), vec3<f32>(0.04));
            let cc_spec = (cc_d * cc_g * cc_f) / max(4.0 * ndotv * ndotl_s, 1e-5);
            spec_contrib += cc_spec * spec_norm * clearcoat * radiance * ndotl_s * vis;
        }

        lo_diff += sanitize_radiance(diff_term * coat_atten * radiance * vis);
        lo_spec += sanitize_radiance(spec_contrib);
    }
    let lo = lo_diff + lo_spec;

    // Procedural Studio / Sky IBL (Multi-Scatter GGX + Iridescence + Anisotropy + Sheen + Clearcoat)
    let f_ibl = fresnel_schlick_f90(ndotv, eff_f0, f90 * vec3<f32>(1.0 - roughness * 0.5));
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let irradiance = sample_sky_ibl(n, 0.95);
    let prefiltered = sample_sky_ibl(r_vec, roughness);
    let env_diffuse = kd_ibl * albedo * irradiance;
    let env_spec = prefiltered * f_ibl * ms_comp * (1.0 - roughness * 0.45);
    let env_sheen = select(vec3<f32>(0.0), sample_sky_ibl(r_iso, sheen_rough) * sheen_col * sheen_albedo_v, max_sheen > 0.001);
    let env_cc = select(vec3<f32>(0.0), sample_sky_ibl(r_iso, cc_rough) * (clearcoat * fresnel_schlick(ndotv, vec3<f32>(0.04)).x), clearcoat > 0.01);
    var ambient = sanitize_radiance((((env_diffuse + env_spec) * sheen_scale + env_sheen) * coat_atten + env_cc) * cam.params.y * ao);

    // Glass / transmission refraction with screen-space opaque backdrop, front/back eta switching,
    // TIR, 3-channel RGB chromatic dispersion, roughness blur & Beer-Lambert volume absorption
    let meta_flags = u32(max(sanitize_f32(model.entity_meta.w, 0.0), 0.0) + 0.5);
    let is_selected = (meta_flags & 1u) != 0u;
    let has_opaque_backdrop = (meta_flags & 2u) != 0u;
    let exposure = max(sanitize_f32(cam.camera_pos.w, 1.0), 0.0);
    let tm_mode = u32(max(sanitize_f32(cam.ground_color.w, 0.0), 0.0) + 0.5);

    var rim_add = vec3<f32>(0.0);
    if (is_selected) {
        let rim = pow(1.0 - ndotv, 2.5);
        rim_add = vec3<f32>(1.0, 0.56, 0.12) * rim * 0.65;
    }

    if (transmission > 0.01) {
        let cos_i = clamp(dot(n, v), 0.0, 1.0);
        let disp = clamp(sanitize_f32(mat.irid_params.w, 0.0), 0.0, 0.20);
        let refr_rough = roughness * 0.4;
        var vol_atten = vec3<f32>(1.0);
        if (mat.volume_params.w > 1e-5) {
            let safe_abs = clamp(mat.volume_params.rgb, vec3<f32>(1e-4), vec3<f32>(1.0));
            vol_atten = exp(log(safe_abs) * min(mat.volume_params.w / max(ndotv, 0.35), 24.0));
        }

        if (has_opaque_backdrop && mode == 0u) {
            let cam_dist = length(cam.camera_pos.xyz - in.world_pos);
            let refr_dist = clamp(cam_dist * select(0.12, 0.16, mat.volume_params.w > 1e-5), 0.08, 1.8);
            var refr_bg_lin: vec3<f32>;
            if (disp > 1e-4) {
                let eta_r = select(max(ior - disp, 1.01), 1.0 / max(ior - disp, 1.01), front_facing);
                let eta_g = select(ior, 1.0 / ior, front_facing);
                let eta_b = select(ior + disp, 1.0 / (ior + disp), front_facing);
                let s2_r = eta_r * eta_r * max(0.0, 1.0 - cos_i * cos_i);
                let s2_g = eta_g * eta_g * max(0.0, 1.0 - cos_i * cos_i);
                let s2_b = eta_b * eta_b * max(0.0, 1.0 - cos_i * cos_i);
                let d_r = select(safe_normalize(-eta_r * v + (eta_r * cos_i - sqrt(max(0.0, 1.0 - s2_r))) * n, r_iso), r_iso, s2_r >= 1.0);
                let d_g = select(safe_normalize(-eta_g * v + (eta_g * cos_i - sqrt(max(0.0, 1.0 - s2_g))) * n, r_iso), r_iso, s2_g >= 1.0);
                let d_b = select(safe_normalize(-eta_b * v + (eta_b * cos_i - sqrt(max(0.0, 1.0 - s2_b))) * n, r_iso), r_iso, s2_b >= 1.0);
                let sky_lin = apply_tone_map(vec3<f32>(
                    sample_sky_ibl(d_r, refr_rough).r,
                    sample_sky_ibl(d_g, refr_rough).g,
                    sample_sky_ibl(d_b, refr_rough).b
                ) * cam.params.y * exposure, tm_mode);
                let p_r = project_refracted_uv(in.world_pos, d_r, v, refr_dist);
                let p_g = project_refracted_uv(in.world_pos, d_g, v, refr_dist);
                let p_b = project_refracted_uv(in.world_pos, d_b, v, refr_dist);
                let bg_lin = vec3<f32>(
                    sample_opaque_blurred(p_r.xy, roughness).r,
                    sample_opaque_blurred(p_g.xy, roughness).g,
                    sample_opaque_blurred(p_b.xy, roughness).b
                );
                refr_bg_lin = vec3<f32>(
                    mix(sky_lin.r, bg_lin.r, p_r.z),
                    mix(sky_lin.g, bg_lin.g, p_g.z),
                    mix(sky_lin.b, bg_lin.b, p_b.z)
                ) * albedo * vol_atten;
            } else {
                let eta = select(ior, 1.0 / ior, front_facing);
                let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
                let refr_dir = select(
                    safe_normalize(-eta * v + (eta * cos_i - sqrt(max(0.0, 1.0 - sin2_t))) * n, r_iso),
                    r_iso,
                    sin2_t >= 1.0
                );
                let sky_lin = apply_tone_map(sample_sky_ibl(refr_dir, refr_rough) * cam.params.y * exposure, tm_mode);
                let proj = project_refracted_uv(in.world_pos, refr_dir, v, refr_dist);
                let bg_lin = sample_opaque_blurred(proj.xy, roughness);
                refr_bg_lin = mix(sky_lin, bg_lin, proj.z) * albedo * vol_atten;
            }
            let opaque_lin = apply_tone_map(sanitize_radiance(lo + ambient + emissive_col + rim_add) * exposure, tm_mode);
            let spec_amb = sanitize_radiance(((env_spec * sheen_scale + env_sheen) * coat_atten + env_cc) * cam.params.y);
            let spec_lin = apply_tone_map(sanitize_radiance(lo_spec + spec_amb + emissive_col + rim_add) * exposure, tm_mode);
            let f_trans = clamp(vec3<f32>(1.0) - f_ibl, vec3<f32>(0.0), vec3<f32>(1.0));
            let glass_lin = clamp(refr_bg_lin * f_trans + spec_lin, vec3<f32>(0.0), vec3<f32>(1.0));
            var final_lin = clamp(mix(opaque_lin, glass_lin, transmission), vec3<f32>(0.0), vec3<f32>(1.0));
            let fog = compute_height_fog(in.world_pos);
            if (fog.w < 0.9999) {
                let fog_lin = apply_tone_map(fog.xyz * exposure, tm_mode);
                final_lin = clamp(mix(fog_lin, final_lin, fog.w), vec3<f32>(0.0), vec3<f32>(1.0));
            }
            let out_a = select(1.0, albedo_alpha, alpha_mode == 2u && albedo_alpha < 0.99);
            return vec4<f32>(sanitize_radiance(linear_to_srgb(final_lin)), out_a);
        }

        var refr_sky: vec3<f32>;
        if (disp > 1e-4) {
            let eta_r = select(max(ior - disp, 1.01), 1.0 / max(ior - disp, 1.01), front_facing);
            let eta_g = select(ior, 1.0 / ior, front_facing);
            let eta_b = select(ior + disp, 1.0 / (ior + disp), front_facing);
            let s2_r = eta_r * eta_r * max(0.0, 1.0 - cos_i * cos_i);
            let s2_g = eta_g * eta_g * max(0.0, 1.0 - cos_i * cos_i);
            let s2_b = eta_b * eta_b * max(0.0, 1.0 - cos_i * cos_i);
            let d_r = select(safe_normalize(-eta_r * v + (eta_r * cos_i - sqrt(max(0.0, 1.0 - s2_r))) * n, r_iso), r_iso, s2_r >= 1.0);
            let d_g = select(safe_normalize(-eta_g * v + (eta_g * cos_i - sqrt(max(0.0, 1.0 - s2_g))) * n, r_iso), r_iso, s2_g >= 1.0);
            let d_b = select(safe_normalize(-eta_b * v + (eta_b * cos_i - sqrt(max(0.0, 1.0 - s2_b))) * n, r_iso), r_iso, s2_b >= 1.0);
            refr_sky = vec3<f32>(
                sample_sky_ibl(d_r, refr_rough).r,
                sample_sky_ibl(d_g, refr_rough).g,
                sample_sky_ibl(d_b, refr_rough).b
            );
        } else {
            let eta = select(ior, 1.0 / ior, front_facing);
            let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
            let refr_dir = select(
                safe_normalize(-eta * v + (eta * cos_i - sqrt(max(0.0, 1.0 - sin2_t))) * n, r_iso),
                r_iso,
                sin2_t >= 1.0
            );
            refr_sky = sample_sky_ibl(refr_dir, refr_rough);
        }
        let refr_col = refr_sky * albedo * vol_atten;
        ambient = mix(ambient, refr_col * 0.9 + env_spec * 1.4, transmission * 0.8);
    }

    var color = apply_height_fog(sanitize_radiance(lo + ambient + emissive_col + rim_add), in.world_pos);

    // Mode 1: Wireframe overlay mode uses clean neutral shading base
    if (mode == 1u) {
        color = mix(color, vec3<f32>(0.32, 0.35, 0.40) * (0.4 + 0.6 * max(dot(n, normalize(vec3<f32>(0.4, 0.8, 0.5))), 0.0)), 0.55);
    }

    color = apply_tone_map(color * exposure, tm_mode);
    color = linear_to_srgb(color);
    return vec4<f32>(sanitize_radiance(color), select(1.0, albedo_alpha, alpha_mode == 2u));
}
