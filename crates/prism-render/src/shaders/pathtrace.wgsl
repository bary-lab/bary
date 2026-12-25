// Prism3D Native WGSL Compute GPU Path Tracer (Cycles-Class Physically-Based Light Transport)
// Supports: SAH Linear BVH2 traversal, Cook-Torrance GGX, Lambertian Diffuse, Dielectric Glass
// Transmission/Refraction (Snell + Schlick), Clearcoat, Emissive Area Lights, Analytic Soft Sun +
// Sky GI, Depth-of-Field, Progressive Accumulation, and Albedo/Normal G-Buffer AOVs for Denoising.

struct PtParams {
    cam_pos: vec4<f32>,         // xyz = pos, w = aperture (lens radius)
    cam_forward: vec4<f32>,     // xyz = forward, w = focus_dist
    cam_right: vec4<f32>,       // xyz = right * tan_half_fov * aspect, w = pad
    cam_up: vec4<f32>,          // xyz = up * tan_half_fov, w = pad
    sky_zenith: vec4<f32>,      // rgb = zenith, w = ambient_intensity
    sky_horizon: vec4<f32>,     // rgb = horizon, w = exposure
    ground_color: vec4<f32>,    // rgb = ground, w = sun_intensity
    sun_dir_color: vec4<f32>,   // xyz = dir towards sun, w = sun_angular_radius
    sun_rgb: vec4<f32>,         // rgb = sun color, w = pad
    dims: vec4<u32>,            // x = width, y = height, z = frame_index, w = max_bounces
    counts: vec4<u32>,          // x = node_count, y = tri_count, z = mat_count, w = samples_per_dispatch
};

struct GpuBvhNode {
    aabb_min: vec3<f32>,
    left_or_first: u32,
    aabb_max: vec3<f32>,
    tri_count: u32,
};

struct GpuTri {
    v0: vec4<f32>,   // xyz = pos0, w = material_index (as f32 bits -> use bitcast or round)
    e1: vec4<f32>,   // xyz = v1 - v0, w = u0
    e2: vec4<f32>,   // xyz = v2 - v0, w = v0
    n0: vec4<f32>,   // xyz = norm0, w = u1
    n1: vec4<f32>,   // xyz = norm1, w = v1
    n2: vec4<f32>,   // xyz = norm2, w = u2
    uv_extra: vec4<f32>, // x = v2, y = mat_idx_f32, z = pad, w = pad
};

struct GpuPtMaterial {
    base_color: vec4<f32>,   // rgb = linear albedo, w = metallic
    params: vec4<f32>,       // x = roughness, y = ior, z = transmission, w = clearcoat
    emissive: vec4<f32>,     // rgb = emissive * strength, w = pad
};

@group(0) @binding(0) var<uniform> pt: PtParams;
@group(0) @binding(1) var<storage, read> bvh_nodes: array<GpuBvhNode>;
@group(0) @binding(2) var<storage, read> triangles: array<GpuTri>;
@group(0) @binding(3) var<storage, read> materials: array<GpuPtMaterial>;
@group(0) @binding(4) var<storage, read_write> accum_buf: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> gbuf_albedo: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> gbuf_normal: array<vec4<f32>>;

const PI: f32 = 3.14159265359;
const INF: f32 = 1e30;

// PCG hash PRNG
fn pcg_hash(input: u32) -> u32 {
    let state = input * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn rand_f32(seed: ptr<function, u32>) -> f32 {
    *seed = pcg_hash(*seed);
    return f32(*seed) / 4294967296.0;
}

fn make_onb(n: vec3<f32>) -> mat3x3<f32> {
    let up = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), abs(n.y) < 0.99);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    return mat3x3<f32>(t, b, n);
}

fn sample_cosine_hemisphere(n: vec3<f32>, seed: ptr<function, u32>) -> vec3<f32> {
    let r1 = rand_f32(seed);
    let r2 = rand_f32(seed);
    let phi = 2.0 * PI * r1;
    let r = sqrt(r2);
    let local_d = vec3<f32>(r * cos(phi), r * sin(phi), sqrt(max(0.0, 1.0 - r2)));
    return normalize(make_onb(n) * local_d);
}

fn sample_ggx_half(n: vec3<f32>, roughness: f32, seed: ptr<function, u32>) -> vec3<f32> {
    let a = max(roughness * roughness, 0.002);
    let u1 = rand_f32(seed);
    let u2 = rand_f32(seed);
    let phi = 2.0 * PI * u1;
    let cos_theta = sqrt(max(0.0, (1.0 - u2) / max(1.0 + (a * a - 1.0) * u2, 1e-6)));
    let sin_theta = sqrt(max(0.0, 1.0 - cos_theta * cos_theta));
    let local_h = vec3<f32>(sin_theta * cos(phi), sin_theta * sin(phi), cos_theta);
    return normalize(make_onb(n) * local_h);
}

fn sample_cone(dir: vec3<f32>, angular_radius: f32, seed: ptr<function, u32>) -> vec3<f32> {
    let cos_max = cos(angular_radius);
    let u1 = rand_f32(seed);
    let u2 = rand_f32(seed);
    let cos_theta = mix(cos_max, 1.0, u1);
    let sin_theta = sqrt(max(0.0, 1.0 - cos_theta * cos_theta));
    let phi = 2.0 * PI * u2;
    let local_d = vec3<f32>(sin_theta * cos(phi), sin_theta * sin(phi), cos_theta);
    return normalize(make_onb(dir) * local_d);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_dielectric(cos_theta: f32, ior_ratio: f32) -> f32 {
    let r0 = (1.0 - ior_ratio) / (1.0 + ior_ratio);
    let r02 = r0 * r0;
    return r02 + (1.0 - r02) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn eval_sky(dir: vec3<f32>) -> vec3<f32> {
    let y = clamp(dir.y, -1.0, 1.0);
    let upper = mix(pt.sky_horizon.rgb, pt.sky_zenith.rgb, pow(max(y, 0.0), 0.5));
    let lower = mix(pt.sky_horizon.rgb * 0.45, pt.ground_color.rgb, clamp(-y * 3.0, 0.0, 1.0));
    var col = select(lower, upper, y >= 0.0) * max(pt.sky_zenith.w, 0.35) * 1.4;
    let sun_dir = normalize(pt.sun_dir_color.xyz);
    let sd = max(dot(dir, sun_dir), 0.0);
    col += pt.sun_rgb.rgb * pow(sd, 32.0) * 0.35;
    if (sd > cos(pt.sun_dir_color.w)) {
        col += pt.sun_rgb.rgb * pt.ground_color.w * 2.5;
    }
    return col;
}

fn intersect_aabb(ro: vec3<f32>, inv_rd: vec3<f32>, bmin: vec3<f32>, bmax: vec3<f32>, best_t: f32) -> f32 {
    let t0 = (bmin - ro) * inv_rd;
    let t1 = (bmax - ro) * inv_rd;
    let tmin_v = min(t0, t1);
    let tmax_v = max(t0, t1);
    let near = max(max(tmin_v.x, tmin_v.y), max(tmin_v.z, 0.0005));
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
};

fn trace_ray(ro: vec3<f32>, rd: vec3<f32>, max_t: f32, any_hit: bool) -> HitInfo {
    var out: HitInfo;
    out.hit = false;
    out.t = max_t;
    out.mat_idx = 0u;
    if (pt.counts.x == 0u || pt.counts.y == 0u) {
        return out;
    }

    let inv_rd = vec3<f32>(
        1.0 / select(rd.x, 1e-8, abs(rd.x) < 1e-8),
        1.0 / select(rd.y, 1e-8, abs(rd.y) < 1e-8),
        1.0 / select(rd.z, 1e-8, abs(rd.z) < 1e-8),
    );

    var stack: array<u32, 64>;
    var sp = 0u;
    stack[0] = 0u;
    sp = 1u;

    var best_u = 0.0;
    var best_v = 0.0;
    var best_tri = 0u;

    while (sp > 0u) {
        sp -= 1u;
        let idx = stack[sp];
        let node = bvh_nodes[idx];
        if (intersect_aabb(ro, inv_rd, node.aabb_min, node.aabb_max, out.t) >= INF) {
            continue;
        }
        if (node.tri_count > 0u) {
            let start = node.left_or_first;
            let end = start + node.tri_count;
            for (var ti = start; ti < end; ti++) {
                let tri = triangles[ti];
                let h = cross(rd, tri.e2.xyz);
                let a = dot(tri.e1.xyz, h);
                if (abs(a) < 1e-7) {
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
                if (t > 0.0005 && t < out.t) {
                    out.hit = true;
                    out.t = t;
                    best_u = u;
                    best_v = v;
                    best_tri = ti;
                    if (any_hit) {
                        return out;
                    }
                }
            }
        } else {
            let left = idx + 1u;
            let right = node.left_or_first;
            let dl = intersect_aabb(ro, inv_rd, bvh_nodes[left].aabb_min, bvh_nodes[left].aabb_max, out.t);
            let dr = intersect_aabb(ro, inv_rd, bvh_nodes[right].aabb_min, bvh_nodes[right].aabb_max, out.t);
            if (dl < INF && dr < INF) {
                if (dl < dr) {
                    if (sp + 2u <= 64u) {
                        stack[sp] = right;
                        stack[sp + 1u] = left;
                        sp += 2u;
                    }
                } else {
                    if (sp + 2u <= 64u) {
                        stack[sp] = left;
                        stack[sp + 1u] = right;
                        sp += 2u;
                    }
                }
            } else if (dl < INF && sp < 64u) {
                stack[sp] = left;
                sp += 1u;
            } else if (dr < INF && sp < 64u) {
                stack[sp] = right;
                sp += 1u;
            }
        }
    }

    if (out.hit) {
        let tri = triangles[best_tri];
        out.pos = ro + rd * out.t;
        let w = 1.0 - best_u - best_v;
        let gn = normalize(cross(tri.e1.xyz, tri.e2.xyz));
        let sn = normalize(tri.n0.xyz * w + tri.n1.xyz * best_u + tri.n2.xyz * best_v);
        out.front_face = dot(rd, gn) < 0.0;
        out.geom_normal = select(-gn, gn, out.front_face);
        out.normal = select(-sn, sn, dot(sn, out.geom_normal) >= 0.0);
        out.mat_idx = u32(tri.uv_extra.y + 0.5);
    }
    return out;
}

@compute @workgroup_size(8, 8, 1)
fn cs_pathtrace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = pt.dims.x;
    let h = pt.dims.y;
    if (gid.x >= w || gid.y >= h) {
        return;
    }
    let pixel_idx = gid.y * w + gid.x;
    let base_frame = pt.dims.z;
    let spp_dispatch = max(pt.counts.w, 1u);
    let max_bounces = pt.dims.w;

    var total_radiance = vec3<f32>(0.0);
    var first_albedo = vec3<f32>(0.0);
    var first_normal = vec3<f32>(0.0, 1.0, 0.0);
    var first_depth = 1000.0;

    for (var s = 0u; s < spp_dispatch; s++) {
        let sample_idx = base_frame + s;
        var seed = pcg_hash(pixel_idx * 1973u + sample_idx * 9277u + 26699u);

        let jx = rand_f32(&seed);
        let jy = rand_f32(&seed);
        let ndc_x = ((f32(gid.x) + jx) / f32(w)) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((f32(gid.y) + jy) / f32(h)) * 2.0;

        var ro = pt.cam_pos.xyz;
        var rd = normalize(pt.cam_forward.xyz + pt.cam_right.xyz * ndc_x + pt.cam_up.xyz * ndc_y);

        // Optional physical thin-lens Depth-of-Field
        if (pt.cam_pos.w > 0.0001) {
            let focus_pt = ro + rd * pt.cam_forward.w;
            let r = sqrt(rand_f32(&seed)) * pt.cam_pos.w;
            let a = rand_f32(&seed) * 2.0 * PI;
            let right_u = normalize(pt.cam_right.xyz);
            let up_u = normalize(pt.cam_up.xyz);
            ro += (right_u * cos(a) + up_u * sin(a)) * r;
            rd = normalize(focus_pt - ro);
        }

        var throughput = vec3<f32>(1.0);
        var radiance = vec3<f32>(0.0);

        for (var bounce = 0u; bounce < max_bounces; bounce++) {
            let hit = trace_ray(ro, rd, INF, false);
            if (!hit.hit) {
                let sky = eval_sky(rd);
                radiance += throughput * sky;
                if (bounce == 0u && s == 0u) {
                    first_albedo = clamp(sky, vec3<f32>(0.0), vec3<f32>(1.0));
                    first_normal = -rd;
                    first_depth = 500.0;
                }
                break;
            }

            let mat = materials[min(hit.mat_idx, pt.counts.z - 1u)];
            let albedo = mat.base_color.rgb;
            let metallic = mat.base_color.w;
            let roughness = clamp(mat.params.x, 0.02, 1.0);
            let ior = max(mat.params.y, 1.01);
            let transmission = mat.params.z;
            let clearcoat = mat.params.w;

            if (bounce == 0u && s == 0u) {
                first_albedo = albedo;
                first_normal = hit.normal;
                first_depth = hit.t;
            }

            // Self-emission (Mesh Area Lights)
            radiance += throughput * mat.emissive.rgb;

            // Next-Event Estimation (Direct Analytic Soft Sun Lighting) for opaque surfaces
            if (transmission < 0.5 && pt.ground_color.w > 0.01) {
                let sun_dir = sample_cone(normalize(pt.sun_dir_color.xyz), pt.sun_dir_color.w, &seed);
                let ndotl = dot(hit.normal, sun_dir);
                if (ndotl > 0.0) {
                    let shadow_hit = trace_ray(hit.pos + hit.geom_normal * 0.002, sun_dir, INF, true);
                    if (!shadow_hit.hit) {
                        let v = -rd;
                        let h_vec = normalize(v + sun_dir);
                        let ndoth = max(dot(hit.normal, h_vec), 0.0);
                        let ndotv = max(dot(hit.normal, v), 0.001);
                        let f0 = mix(vec3<f32>(0.04), albedo, metallic);
                        let f = fresnel_schlick(max(dot(h_vec, v), 0.0), f0);
                        let a2 = roughness * roughness * roughness * roughness;
                        let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
                        let d_ggx = a2 / max(PI * denom * denom, 1e-5);
                        let spec = (d_ggx * f) / max(4.0 * ndotv * ndotl + 0.15, 1e-4);
                        let diff = (vec3<f32>(1.0) - f) * (1.0 - metallic) * albedo / PI;
                        let direct = (diff + min(spec, vec3<f32>(12.0))) * pt.sun_rgb.rgb * pt.ground_color.w * ndotl;
                        radiance += throughput * direct;
                    }
                }
            }

            // Sample next bounce direction (Glass / Metallic / Clearcoat / Diffuse)
            let v = -rd;
            let ndotv = max(dot(hit.normal, v), 0.001);

            if (transmission > 0.01 && rand_f32(&seed) < transmission) {
                // Dielectric Glass Refraction + Fresnel Reflection
                let eta = select(ior, 1.0 / ior, hit.front_face);
                let micro_n = sample_ggx_half(hit.normal, roughness * 0.5, &seed);
                let cos_i = min(dot(v, micro_n), 1.0);
                let sin2_t = eta * eta * max(0.0, 1.0 - cos_i * cos_i);
                let fr = fresnel_dielectric(cos_i, eta);
                if (sin2_t > 1.0 || rand_f32(&seed) < fr) {
                    rd = reflect(-v, micro_n);
                    ro = hit.pos + hit.geom_normal * 0.002;
                } else {
                    rd = normalize(refract(-v, micro_n, eta));
                    ro = hit.pos - hit.geom_normal * 0.002;
                    throughput *= mix(vec3<f32>(1.0), albedo, 0.65);
                }
            } else {
                let f0 = mix(vec3<f32>(0.04), albedo, metallic);
                let f = fresnel_schlick(ndotv, f0);
                let spec_prob = clamp(max(max(f.r, f.g), f.b) + metallic * 0.5 + clearcoat * 0.25, 0.08, 0.96);

                if (rand_f32(&seed) < spec_prob) {
                    let eff_rough = select(roughness, roughness * 0.35, clearcoat > 0.3 && rand_f32(&seed) < clearcoat);
                    let h_vec = sample_ggx_half(hit.normal, eff_rough, &seed);
                    let next_d = reflect(-v, h_vec);
                    if (dot(next_d, hit.geom_normal) <= 0.0) {
                        rd = sample_cosine_hemisphere(hit.normal, &seed);
                        throughput *= albedo;
                    } else {
                        rd = normalize(next_d);
                        let f_h = fresnel_schlick(max(dot(h_vec, v), 0.0), f0);
                        throughput *= min(f_h / spec_prob, vec3<f32>(2.5));
                    }
                    ro = hit.pos + hit.geom_normal * 0.002;
                } else {
                    rd = sample_cosine_hemisphere(hit.normal, &seed);
                    ro = hit.pos + hit.geom_normal * 0.002;
                    throughput *= albedo * (1.0 - metallic) / max(1.0 - spec_prob, 0.05);
                }
            }

            // Firefly clamp for rapid convergence
            throughput = min(throughput, vec3<f32>(4.0));

            // Russian Roulette termination after bounce 2
            if (bounce >= 2u) {
                let p = clamp(max(throughput.r, max(throughput.g, throughput.b)), 0.08, 0.95);
                if (rand_f32(&seed) > p) {
                    break;
                }
                throughput /= p;
            }
        }

        // Clamp extreme per-sample fireflies
        let lum = dot(radiance, vec3<f32>(0.2126, 0.7152, 0.0722));
        if (lum > 18.0) {
            radiance *= 18.0 / lum;
        }
        total_radiance += radiance;
    }

    if (base_frame == 0u) {
        accum_buf[pixel_idx] = vec4<f32>(total_radiance, f32(spp_dispatch));
        gbuf_albedo[pixel_idx] = vec4<f32>(first_albedo, 1.0);
        gbuf_normal[pixel_idx] = vec4<f32>(first_normal, first_depth);
    } else {
        let prev = accum_buf[pixel_idx];
        accum_buf[pixel_idx] = vec4<f32>(prev.rgb + total_radiance, prev.w + f32(spp_dispatch));
    }
}
