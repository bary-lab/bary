struct ShadowUniform {
    light_view_proj: mat4x4<f32>,
};

struct ModelUniform {
    model: mat4x4<f32>,
    normal_mat: mat4x4<f32>,
    entity_meta: vec4<f32>,
};

struct MaterialUniform {
    base_color: vec4<f32>,
    pbr_params: vec4<f32>,
    emissive: vec4<f32>,
    extra: vec4<f32>,         // y = has_albedo_tex
    khr_flags: vec4<f32>,     // y = alpha_mode, z = alpha_cutoff
    spec_params: vec4<f32>,
    sheen_params: vec4<f32>,
    irid_params: vec4<f32>,
    aniso_params: vec4<f32>,
    volume_params: vec4<f32>,
    proc_meta: vec4<f32>,
    proc_extra: vec4<f32>,
    proc_extra2: vec4<f32>,
    sss_params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> shadow: ShadowUniform;
@group(1) @binding(0) var<uniform> model: ModelUniform;
@group(2) @binding(0) var<uniform> mat: MaterialUniform;
@group(2) @binding(1) var albedo_tex: texture_2d<f32>;
@group(2) @binding(4) var mat_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
};

struct MaskVertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) vert_color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> @builtin(position) vec4<f32> {
    let world_pos = model.model * vec4<f32>(in.position, 1.0);
    return shadow.light_view_proj * world_pos;
}

@vertex
fn vs_mask(in: VertexInput) -> MaskVertexOutput {
    let world_pos = model.model * vec4<f32>(in.position, 1.0);
    var out: MaskVertexOutput;
    out.clip_pos = shadow.light_view_proj * world_pos;
    out.uv = in.uv;
    out.vert_color = in.color;
    return out;
}

@fragment
fn fs_mask(in: MaskVertexOutput) {
    let tex_alpha = textureSample(albedo_tex, mat_sampler, in.uv).a;
    var alpha = mat.base_color.a * in.vert_color.a;
    if (mat.extra.y > 0.5) {
        alpha = alpha * tex_alpha;
    }
    if (alpha < mat.khr_flags.z) {
        discard;
    }
}
