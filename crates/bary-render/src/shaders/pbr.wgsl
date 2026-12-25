struct CameraUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,     // xyz = pos, w = exposure
    params: vec4<f32>,         // x = shading_mode (u32 bits as f32), y = ambient_intensity, z = near, w = far
    sky_zenith: vec4<f32>,     // rgb = zenith, w = light_count
    sky_horizon: vec4<f32>,    // rgb = horizon, w = pad
    ground_color: vec4<f32>,   // rgb = ground, w = pad
    sun_dir_color: vec4<f32>,  // xyz = sun dir (towards light), w = pad
    light_view_proj: mat4x4<f32>,
};

struct GpuLight {
    pos_kind: vec4<f32>,      // xyz = pos, w = kind (0=dir, 1=point, 2=spot)
    dir_range: vec4<f32>,     // xyz = dir (light travels toward), w = range
    color_int: vec4<f32>,     // rgb = color, w = intensity
    spot_params: vec4<f32>,   // x = cos_inner, y = cos_outer, z = cast_shadows, w = enabled
};

struct ModelUniform {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    entity_meta: vec4<f32>,   // rgb = entity_id_color, w = selected (0 or 1)
};

struct MaterialUniform {
    base_color: vec4<f32>,
    pbr_params: vec4<f32>,    // x = metallic, y = roughness, z = clearcoat, w = clearcoat_roughness
    emissive: vec4<f32>,      // rgb = emissive * strength, w = transmission
    extra: vec4<f32>,         // x = ior, y = has_albedo_tex, z = has_normal_tex, w = has_mr_tex
};

@group(0) @binding(0) var<uniform> cam: CameraUniform;
@group(0) @binding(1) var<storage, read> lights: array<GpuLight>;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;

@group(1) @binding(0) var<uniform> model: ModelUniform;

@group(2) @binding(0) var<uniform> mat: MaterialUniform;
@group(2) @binding(1) var albedo_tex: texture_2d<f32>;
@group(2) @binding(2) var normal_tex: texture_2d<f32>;
@group(2) @binding(3) var mr_tex: texture_2d<f32>;
@group(2) @binding(4) var mat_sampler: sampler;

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
    out.shadow_pos = cam.light_view_proj * vec4<f32>(world_p.xyz + out.world_normal * 0.015, 1.0);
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

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    return f0 + (max(vec3<f32>(1.0 - roughness), f0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn sample_sky_ibl(dir: vec3<f32>, roughness: f32) -> vec3<f32> {
    let d = safe_normalize(dir, vec3<f32>(0.0, 1.0, 0.0));
    let y = clamp(d.y, -1.0, 1.0);
    let sky_t = pow(max(y, 0.0), 0.55);
    let upper = mix(cam.sky_horizon.rgb, cam.sky_zenith.rgb, sky_t);
    let lower = mix(cam.sky_horizon.rgb * 0.55, cam.ground_color.rgb, clamp(-y * 2.0, 0.0, 1.0));
    var col = select(lower, upper, y >= 0.0);
    let sun_dir = safe_normalize(cam.sun_dir_color.xyz, vec3<f32>(0.0, 1.0, 0.0));
    let sun_dot = max(dot(d, sun_dir), 0.0);
    let spec_pow = mix(128.0, 4.0, roughness * roughness);
    col += vec3<f32>(1.0, 0.96, 0.90) * pow(sun_dot, spec_pow) * mix(1.4, 0.15, roughness);
    return sanitize_radiance(col);
}

fn sample_shadow_pcf(shadow_pos: vec4<f32>) -> f32 {
    let proj = shadow_pos.xyz / max(abs(shadow_pos.w), 1e-6);
    let uv = vec2<f32>(proj.x * 0.5 + 0.5, -proj.y * 0.5 + 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || proj.z < 0.0 || proj.z > 1.0) {
        return 1.0;
    }
    let texel = 1.0 / 2048.0;
    var vis = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let off = vec2<f32>(f32(x), f32(y)) * texel;
            vis += textureSampleCompare(shadow_map, shadow_sampler, uv + off, proj.z - 0.0012);
        }
    }
    return vis / 9.0;
}

fn aces_tonemap(x_in: vec3<f32>) -> vec3<f32> {
    let x = sanitize_radiance(x_in);
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let mode = u32(cam.params.x + 0.5);

    // Flip interpolated normal accurately for double-sided backfaces
    var n = safe_normalize(in.world_normal, vec3<f32>(0.0, 1.0, 0.0));
    if (!front_facing) {
        n = -n;
    }

    // Normal mapping if bound (safe Gram-Schmidt tangent frame immune to parallel tangent)
    if (mat.extra.z > 0.5) {
        let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.y) < 0.99);
        let fallback_t = safe_normalize(cross(up, n), vec3<f32>(1.0, 0.0, 0.0));
        let t = safe_normalize(in.world_tangent.xyz - n * dot(n, in.world_tangent.xyz), fallback_t);
        let b = safe_normalize(cross(n, t), vec3<f32>(0.0, 0.0, 1.0)) * in.world_tangent.w;
        let map_n = textureSample(normal_tex, mat_sampler, in.uv).xyz * 2.0 - 1.0;
        n = safe_normalize(t * map_n.x + b * map_n.y + n * map_n.z, n);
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

    var albedo_sample = mat.base_color * in.vert_color;
    var albedo = pow(max(sanitize_vec3(albedo_sample.rgb), vec3<f32>(0.0)), vec3<f32>(2.2));
    if (mat.extra.y > 0.5) {
        albedo *= sanitize_radiance(textureSample(albedo_tex, mat_sampler, in.uv).rgb);
    }

    // Mode 5: Unlit
    if (mode == 5u) {
        return vec4<f32>(sanitize_radiance(albedo_sample.rgb + mat.emissive.rgb), 1.0);
    }

    var metallic = clamp(sanitize_f32(mat.pbr_params.x, 0.0), 0.0, 1.0);
    var roughness = clamp(sanitize_f32(mat.pbr_params.y, 0.5), 0.04, 1.0);
    if (mat.extra.w > 0.5) {
        let mr = textureSample(mr_tex, mat_sampler, in.uv);
        roughness = clamp(roughness * sanitize_f32(mr.g, 1.0), 0.04, 1.0);
        metallic = clamp(metallic * sanitize_f32(mr.b, 1.0), 0.0, 1.0);
    }

    let v = safe_normalize(cam.camera_pos.xyz - in.world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let ndotv = max(dot(n, v), 0.001);
    let r_vec = safe_normalize(reflect(-v, n), n);

    let ior = max(sanitize_f32(mat.extra.x, 1.5), 1.01);
    let f0_dielectric = pow((ior - 1.0) / (ior + 1.0), 2.0);
    let f0 = mix(vec3<f32>(f0_dielectric), albedo, metallic);

    let shadow_vis = sample_shadow_pcf(in.shadow_pos);
    let light_count = u32(cam.sky_zenith.w + 0.5);
    var lo = vec3<f32>(0.0);

    for (var i = 0u; i < light_count; i++) {
        let light = lights[i];
        if (light.spot_params.w < 0.5) {
            continue;
        }
        let kind = u32(light.pos_kind.w + 0.5);
        var l_dir = vec3<f32>(0.0, 1.0, 0.0);
        var radiance = sanitize_radiance(light.color_int.rgb * light.color_int.w);
        var vis = 1.0;

        if (kind == 0u) {
            l_dir = safe_normalize(-light.dir_range.xyz, vec3<f32>(0.0, 1.0, 0.0));
            if (light.spot_params.z > 0.5) {
                vis = shadow_vis;
            }
        } else {
            let to_light = light.pos_kind.xyz - in.world_pos;
            let dist = length(to_light);
            l_dir = to_light / max(dist, 1e-4);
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
            }
        }

        let ndotl = max(dot(n, l_dir), 0.0);
        if (ndotl <= 0.0) {
            continue;
        }

        let h = safe_normalize(v + l_dir, n);
        let ndf = distribution_ggx(n, h, roughness);
        let g = geometry_smith(n, v, l_dir, roughness);
        let f = fresnel_schlick(max(dot(h, v), 0.0), f0);

        let spec = (ndf * g * f) / max(4.0 * ndotv * ndotl, 1e-5);
        let ks = f;
        let kd = (vec3<f32>(1.0) - ks) * (1.0 - metallic) * (1.0 - mat.emissive.w * 0.85);
        var contrib = (kd * albedo / PI + spec) * radiance * ndotl * vis;

        // Clearcoat specular layer
        let clearcoat = clamp(sanitize_f32(mat.pbr_params.z, 0.0), 0.0, 1.0);
        if (clearcoat > 0.01) {
            let cc_rough = clamp(sanitize_f32(mat.pbr_params.w, 0.1), 0.04, 1.0);
            let cc_d = distribution_ggx(n, h, cc_rough);
            let cc_g = geometry_smith(n, v, l_dir, cc_rough);
            let cc_f = fresnel_schlick(max(dot(h, v), 0.0), vec3<f32>(0.04));
            let cc_spec = (cc_d * cc_g * cc_f) / max(4.0 * ndotv * ndotl, 1e-5);
            contrib += cc_spec * clearcoat * radiance * ndotl * vis;
        }

        lo += sanitize_radiance(contrib);
    }

    // Procedural Studio / Sky IBL
    let f_ibl = fresnel_schlick_roughness(ndotv, f0, roughness);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let irradiance = sample_sky_ibl(n, 0.95);
    let prefiltered = sample_sky_ibl(r_vec, roughness);
    let env_diffuse = kd_ibl * albedo * irradiance;
    let env_spec = prefiltered * (f_ibl * (1.0 - roughness * 0.55) + vec3<f32>(0.02));
    var ambient = sanitize_radiance((env_diffuse + env_spec) * cam.params.y);

    // Glass / transmission refraction with exact front/back eta switching & Total Internal Reflection (TIR)
    let transmission = clamp(sanitize_f32(mat.emissive.w, 0.0), 0.0, 1.0);
    if (transmission > 0.01) {
        let eta = select(ior, 1.0 / ior, front_facing);
        let cos_i = clamp(dot(n, v), 0.0, 1.0);
        let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
        var refr_dir: vec3<f32>;
        if (sin2_t >= 1.0) {
            // Total Internal Reflection (TIR): reflect cleanly without sqrt NaN
            refr_dir = r_vec;
        } else {
            let cos_t = sqrt(max(0.0, 1.0 - sin2_t));
            refr_dir = safe_normalize(-eta * v + (eta * cos_i - cos_t) * n, r_vec);
        }
        let refr_col = sample_sky_ibl(refr_dir, roughness * 0.4) * albedo;
        ambient = mix(ambient, refr_col * 0.9 + env_spec * 1.4, transmission * 0.8);
    }

    var color = sanitize_radiance(lo + ambient + sanitize_radiance(mat.emissive.rgb));

    // Subtle orange selection Fresnel rim (Blender-inspired selection feedback)
    if (model.entity_meta.w > 0.5) {
        let rim = pow(1.0 - ndotv, 2.5);
        color += vec3<f32>(1.0, 0.56, 0.12) * rim * 0.65;
    }

    // Mode 1: Wireframe overlay mode uses clean neutral shading base
    if (mode == 1u) {
        color = mix(color, vec3<f32>(0.32, 0.35, 0.40) * (0.4 + 0.6 * max(dot(n, normalize(vec3<f32>(0.4, 0.8, 0.5))), 0.0)), 0.55);
    }

    let exposure = max(sanitize_f32(cam.camera_pos.w, 1.0), 0.0);
    color = aces_tonemap(color * exposure);
    color = pow(max(color, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    return vec4<f32>(sanitize_radiance(color), clamp(sanitize_f32(albedo_sample.a, 1.0), 0.0, 1.0));
}
