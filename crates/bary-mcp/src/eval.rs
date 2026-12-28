//! Fast sub-millisecond scene geometry/topology evaluator (`bary eval` / `bary_eval`)
//! and ultra-compact (~850 token) `Bary-Pipe` specification for AI coding agents.

use crate::audit::{AutofixOptions, run_scene_audit, run_scene_autofix};
use crate::state::SharedEngine;
use serde_json::{Map, Value};

#[inline(never)]
fn ev_obj(pairs: &[(&str, Value)]) -> Value {
    let mut m = Map::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert((*k).into(), v.clone());
    }
    Value::Object(m)
}

#[inline(never)]
fn ev_f3(v: [f64; 3]) -> Value {
    Value::Array(vec![Value::from(v[0]), Value::from(v[1]), Value::from(v[2])])
}
use std::time::Instant;

/// Ultra-compact `Bary-Pipe` DSL specification (~850 tokens) designed to fit effortlessly
/// inside any LLM context window (Claude Code, Cursor, Codex, Gemini).
pub const BARY_PIPE_SPEC: &str = r##"# Bary-Pipe DSL (Y-up, meters, RH)
## Vars & Math
$w=2.0; $h=$w*0.25+0.05; $off=[$w/2,$h,0]; $p = <creator> | <mod> ...
## Creators
box(w,h,d)|cube(s)|bevel_box(w,h,d,r=0.03,segs=3)|sphere(r,segs=32,rings=16)|icosphere(r,subdiv=2)|capsule(r,h)|cyl(r,h,segs=36)|cone(r,h,segs=36)|torus(R,r)|plane(w,d)
lathe(profile=[[r,y],...],segs=64,flutes=0,amp=0,cap=true)|tube(path=[[x,y,z],...],r=0.04,r1=,segs=24,subdiv=4,closed=false)|extrude2d(points=[[x,z],...],h=0.2,bevel=0)
gear(teeth=32,r=0.5,thick=0.08,spokes=5,bore=0.08,bevel=0.008)|spring(turns=4.5,r0=0.1,r1=0.4,h=0,wire=0.012)|blade(len=0.65,bw=0.07,ridge=0.02)
loft(stations=[[[x,y,z],...],...],subdiv_u=2,subdiv_v=2,closed=true,cap=true)|fluted_wall(w,h,d,flutes=24)|vase(h,r)|bowl(r,h)|cyclorama(w,d,h)
import("a.glb"|".stl"|".obj"|".usda")|clear(studio=false)
## Modifiers (|)
pos([x,y,z])|move([dx,dy,dz])|rot([rx,ry,rz])|scale(s|[sx,sy,sz])|ground(gap=0)|place(on="$a.top"|.bottom|.front|.back|.left|.right|.center,gap=0,dx=0,dy=0,dz=0)
CSG: cut(cyl(0.3,1)|pos([0.5,0,0]))|union($b,keep=false)|intersect($b)
CAD: bevel(r=0.06,segs=1)|chamfer(r=0.06)|shell(t=0.08,open="top"|"bottom"|"front"|"back"|"left"|"right"|"none")|extrude(face="top"|[0,1,0],dist=0.4)|inset(face="top",t=0.15,depth=0)|subdiv(n=1)|smooth(n=3,factor=0.4)|mirror(axis="x"|"y"|"z",keep=true)|weld(eps=1e-4)
Graph: array(n=4,step=[1,0,0])|radial(n=12,r=0.5,align=true)|parent($p)|tag("mech")
Mat: mat("preset"|"#RRGGBB",rough=,metal=,ior=,trans=,disp=,clearcoat=,emit=[r,g,b],emit_strength=)
Presets: brushed_titanium,brushed_gold,rose_gold,blued_steel,chrome,sapphire,ruby,crystal_glass,nero_marble,travertine,geneva_stripes,carbon_fiber,wood_grain,wet_asphalt,water_ripples,matte_ceramic,terracotta
## Scene, QA, Export & Render
env("luxury_studio"|"golden_hour"|"daylight"|"neon_noir"|"black_studio",exp=,ambient=,fog=,bloom=,elev=,azim=)
light("Key",pos=[-2,3,2],target=[0,0.5,0],size=[2.4,2],color=[1,0.96,0.9],intensity=15,spread=95)
cam(pos=[-2,1.8,2.5],target=[0,0.4,0],fov=36)|cam("auto")|frame(padding=1.35)|orbit(frames=60,fps=30,angle=90)|audit(autofix=true)|eval()
export("o.stl"|".3mf"|".step"|".svg"|".glb"|".obj"|".usda"|".html"|".bary.json"|".barys")
render("o.png",w=1280,h=720,spp=64,bounces=8,mode="pathtrace"|"quad"|"cpu"|"pbr")|render_video("dir",frames=60,w=1280,h=720,spp=24)
"##;

#[inline]
fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

#[inline]
fn round4_arr(a: [f32; 3]) -> [f64; 3] {
    [round4(a[0] as f64), round4(a[1] as f64), round4(a[2] as f64)]
}

/// Evaluate the current scene on CPU: exact per-part topology, watertightness, shell count,
/// Euler characteristic, genus, world-scaled signed volume, surface area, bounding boxes,
/// and deterministic `verify-3d` penetration/floating/frustum audit (with optional autofix).
pub fn eval_scene_json(shared: &SharedEngine, autofix: bool) -> Result<Value, String> {
    let t0 = Instant::now();

    let audit = if autofix {
        run_scene_autofix(
            shared,
            AutofixOptions {
                check_render_exposure: false,
                ..Default::default()
            },
        )?
    } else {
        run_scene_audit(shared, false)?
    };

    let eng = shared.engine.lock().map_err(|e| e.to_string())?;
    let scene = eng.scene();

    let mut parts = Vec::with_capacity(scene.entities.len());
    let mut total_triangles = 0usize;
    let mut total_vertices = 0usize;
    let mut total_volume = 0.0f64;
    let mut total_area = 0.0f64;
    let mut watertight_all = !scene.entities.is_empty();

    for (&eid, ent) in &scene.entities {
        if !ent.visible {
            continue;
        }
        let world_mat = scene.world_matrix(eid);
        let det = world_mat.determinant().abs() as f64;
        let aabb = scene.world_aabb(eid);

        if let Some(mid) = ent.mesh_id
            && let Some(asset) = scene.meshes.get(&mid)
        {
            let mesh = &asset.mesh;
            let diag = mesh.topology_diagnostics();
            let wt = diag.is_watertight_manifold();
            let shells = mesh.connected_component_count();
            let chi = mesh.euler_characteristic();
            let genus = if wt && shells > 0 {
                let g2 = 2 * (shells as i64) - chi;
                if g2 >= 0 && g2 % 2 == 0 {
                    Some(g2 / 2)
                } else {
                    None
                }
            } else {
                None
            };

            let raw_vol = mesh.signed_volume();
            let world_vol = (raw_vol * det).abs();
            // Compute world-space surface area accurately for non-uniform scale
            let world_area = if (world_mat - bary_math::Mat4::IDENTITY).abs_diff_eq(bary_math::Mat4::ZERO, 1e-5) {
                mesh.surface_area()
            } else {
                mesh.transformed(world_mat).surface_area()
            };

            total_triangles += diag.triangle_count;
            total_vertices += diag.vertex_count;
            if wt {
                total_volume += world_vol;
            } else if !ent.tags.iter().any(|t| t == "floor" || t == "environment") {
                watertight_all = false;
            }
            total_area += world_area;

            let (min_arr, max_arr, size_arr) = if let Some(b) = aabb {
                (
                    round4_arr(b.min.to_array()),
                    round4_arr(b.max.to_array()),
                    round4_arr(b.size().to_array()),
                )
            } else {
                ([0.0; 3], [0.0; 3], [0.0; 3])
            };

            parts.push(ev_obj(&[
                ("id", Value::from(eid.0)),
                ("name", Value::from(ent.name.as_str())),
                ("triangles", Value::from(diag.triangle_count)),
                ("vertices", Value::from(diag.vertex_count)),
                ("watertight", Value::Bool(wt)),
                ("shells", Value::from(shells)),
                ("euler", Value::from(chi)),
                ("genus", Value::from(genus)),
                ("boundary_edges", Value::from(diag.boundary_edges)),
                ("non_manifold_edges", Value::from(diag.non_manifold_edges)),
                ("degenerate_triangles", Value::from(diag.degenerate_triangles)),
                ("volume", Value::from(round4(world_vol))),
                ("surface_area", Value::from(round4(world_area))),
                ("aabb_min", ev_f3(min_arr)),
                ("aabb_max", ev_f3(max_arr)),
                ("size", ev_f3(size_arr)),
            ]));
        }
    }

    let bounds = scene.scene_bounds(false);
    let scene_bounds = if bounds.is_valid() {
        ev_obj(&[
            ("min", ev_f3(round4_arr(bounds.min.to_array()))),
            ("max", ev_f3(round4_arr(bounds.max.to_array()))),
            ("size", ev_f3(round4_arr(bounds.size().to_array()))),
            ("center", ev_f3(round4_arr(bounds.center().to_array()))),
        ])
    } else {
        Value::Null
    };

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    Ok(ev_obj(&[
        ("ok", Value::Bool(true)),
        ("elapsed_ms", Value::from(round4(elapsed_ms))),
        ("entity_count", Value::from(parts.len())),
        ("total_triangles", Value::from(total_triangles)),
        ("total_vertices", Value::from(total_vertices)),
        ("watertight_all", Value::Bool(watertight_all)),
        ("total_volume", Value::from(round4(total_volume))),
        ("total_surface_area", Value::from(round4(total_area))),
        ("scene_bounds", scene_bounds),
        ("parts", Value::Array(parts)),
        ("audit", audit),
    ]))
}
