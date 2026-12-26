//! High-Precision Procedural Cinema Asset Composer (`bary-geo/src/assets.rs`).
//! Generates watertight, micro-beveled, studio-grade 3D geometry (luxury product flacons,
//! photography cycloramas, fluted travertine backdrops, deep-reveal architectural window walls,
//! sculptural ceramic/jade vessels, pleated curtains, and layered urban facades) — exportable
//! identically to `.glb` / `.usda` so Bary Studio and Blender Cycles render the EXACT same meshes!

use crate::mesh::{TriMesh, Vertex};
use bary_math::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// High-level semantic cinema asset presets callable directly by AI via MCP (`cinema_create_asset`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "asset", rename_all = "snake_case")]
pub enum CinemaAssetSpec {
    BeveledBox {
        size: [f32; 3],
        #[serde(default = "default_bevel")]
        bevel: f32,
        #[serde(default = "default_bev_segs")]
        segments: u32,
    },
    StudioCyclorama {
        #[serde(default = "default_cyc_w")]
        width: f32,
        #[serde(default = "default_cyc_d")]
        depth: f32,
        #[serde(default = "default_cyc_h")]
        height: f32,
        #[serde(default = "default_cyc_r")]
        curve_radius: f32,
    },
    FlutedBackdrop {
        #[serde(default = "default_flute_w")]
        width: f32,
        #[serde(default = "default_flute_h")]
        height: f32,
        #[serde(default = "default_flute_d")]
        depth: f32,
        #[serde(default = "default_flute_n")]
        flutes: u32,
    },
    SculptedVase {
        #[serde(default = "default_vase_h")]
        height: f32,
        #[serde(default = "default_vase_r")]
        radius: f32,
        #[serde(default = "default_lathe_segs")]
        segments: u32,
    },
    JadeBowl {
        #[serde(default = "default_bowl_r")]
        radius: f32,
        #[serde(default = "default_bowl_h")]
        height: f32,
        #[serde(default = "default_lathe_segs")]
        segments: u32,
    },
    DrapedCurtain {
        #[serde(default = "default_curt_w")]
        width: f32,
        #[serde(default = "default_curt_h")]
        height: f32,
        #[serde(default = "default_curt_f")]
        folds: u32,
    },
    PerfumeFlaconGlass {
        #[serde(default = "default_scale_one")]
        scale: f32,
    },
    PerfumeFlaconLiquid {
        #[serde(default = "default_scale_one")]
        scale: f32,
    },
    PerfumeFlaconCollar {
        #[serde(default = "default_scale_one")]
        scale: f32,
    },
    PerfumeFlaconCap {
        #[serde(default = "default_scale_one")]
        scale: f32,
    },
    ArchWindowWall {
        #[serde(default = "default_wall_w")]
        width: f32,
        #[serde(default = "default_wall_h")]
        height: f32,
        #[serde(default = "default_wall_t")]
        thickness: f32,
    },
    ArchWindowMullions {
        #[serde(default = "default_wall_w")]
        width: f32,
        #[serde(default = "default_wall_h")]
        height: f32,
        #[serde(default = "default_wall_t")]
        thickness: f32,
    },
    CyberFacade {
        #[serde(default = "default_fac_w")]
        width: f32,
        #[serde(default = "default_fac_h")]
        height: f32,
        #[serde(default = "default_fac_d")]
        depth: f32,
        #[serde(default)]
        variant: u32,
    },
    /// Precision surface of revolution around +Y with optional coin-edge / knurled fluting
    /// and automatic watertight end caps (watch cases, bezels, sapphire domes, crowns, chess pieces, carafes).
    Lathe {
        profile: Vec<[f32; 2]>,
        #[serde(default = "default_cad_lathe_segs")]
        segments: u32,
        #[serde(default)]
        flute_count: u32,
        #[serde(default)]
        flute_amp: f32,
        #[serde(default = "default_neg_inf")]
        flute_y_min: f32,
        #[serde(default = "default_pos_inf")]
        flute_y_max: f32,
        #[serde(default = "default_true")]
        cap_ends: bool,
    },
    /// Class-A multi-station Catmull-Rom loft (hypercar shells, sculpted watch lugs, straps, fuselages, handles).
    SplineLoft {
        stations: Vec<Vec<[f32; 3]>>,
        #[serde(default = "default_one_u32")]
        subdiv_u: u32,
        #[serde(default = "default_one_u32")]
        subdiv_v: u32,
        #[serde(default = "default_true")]
        closed_loop: bool,
        #[serde(default = "default_true")]
        cap_ends: bool,
    },
    /// Chamfered horological / mechanical involute gear with multi-spoke skeleton cutouts, hub, and bore.
    InvoluteGear {
        #[serde(default = "default_gear_teeth")]
        teeth: u32,
        #[serde(default = "default_gear_r")]
        pitch_radius: f32,
        #[serde(default = "default_gear_t")]
        thickness: f32,
        #[serde(default = "default_gear_bore")]
        bore_radius: f32,
        #[serde(default = "default_gear_spokes")]
        spokes: u32,
        #[serde(default = "default_gear_rim")]
        rim_width: f32,
        #[serde(default = "default_gear_spoke_w")]
        spoke_width: f32,
        #[serde(default = "default_gear_bevel")]
        bevel: f32,
    },
    /// 3D Archimedean flat spiral (watch hairspring when height == 0) or helical coil spring (height > 0).
    HelicalSpring {
        #[serde(default = "default_spring_turns")]
        turns: f32,
        #[serde(default = "default_spring_r0")]
        inner_radius: f32,
        #[serde(default = "default_spring_r1")]
        outer_radius: f32,
        #[serde(default)]
        height: f32,
        #[serde(default = "default_spring_wire")]
        wire_radius: f32,
        #[serde(default = "default_spring_steps")]
        steps_per_turn: u32,
        #[serde(default = "default_spring_sides")]
        wire_sides: u32,
    },
    /// 4-faceted diamond-ridge tapered blade (haute-horlogerie Dauphine watch hands, sculptural fins).
    FacetedBlade {
        #[serde(default = "default_blade_len")]
        length: f32,
        #[serde(default = "default_blade_tail")]
        tail_length: f32,
        #[serde(default = "default_blade_bw")]
        base_width: f32,
        #[serde(default = "default_blade_tw")]
        tip_width: f32,
        #[serde(default = "default_blade_rh")]
        ridge_height: f32,
    },
    /// Smooth Bishop-frame circular swept tube along a 3D polyline / Catmull-Rom spline with optional taper.
    SweptTube {
        path: Vec<[f32; 3]>,
        #[serde(default = "default_tube_r")]
        radius: f32,
        #[serde(default)]
        radius_end: Option<f32>,
        #[serde(default = "default_tube_segs")]
        segments: u32,
        #[serde(default = "default_tube_subdiv")]
        subdiv: u32,
        #[serde(default)]
        closed: bool,
        #[serde(default = "default_true")]
        cap_ends: bool,
    },
    /// Watertight 2D simple polygon (convex or concave) extrusion along +Y with optional top/bottom chamfer bevel.
    Extrude2D {
        points: Vec<[f32; 2]>,
        #[serde(default = "default_ext_h")]
        height: f32,
        #[serde(default)]
        bevel: f32,
    },
}

fn default_tube_r() -> f32 { 0.04 }
fn default_tube_segs() -> u32 { 24 }
fn default_tube_subdiv() -> u32 { 4 }
fn default_ext_h() -> f32 { 0.2 }

fn default_bevel() -> f32 { 0.04 }
fn default_bev_segs() -> u32 { 4 }
fn default_cyc_w() -> f32 { 14.0 }
fn default_cyc_d() -> f32 { 10.0 }
fn default_cyc_h() -> f32 { 7.0 }
fn default_cyc_r() -> f32 { 2.2 }
fn default_flute_w() -> f32 { 3.2 }
fn default_flute_h() -> f32 { 2.8 }
fn default_flute_d() -> f32 { 0.25 }
fn default_flute_n() -> u32 { 18 }
fn default_vase_h() -> f32 { 0.72 }
fn default_vase_r() -> f32 { 0.22 }
fn default_lathe_segs() -> u32 { 56 }
fn default_bowl_r() -> f32 { 0.34 }
fn default_bowl_h() -> f32 { 0.16 }
fn default_curt_w() -> f32 { 1.9 }
fn default_curt_h() -> f32 { 3.4 }
fn default_curt_f() -> u32 { 9 }
fn default_scale_one() -> f32 { 1.0 }
fn default_wall_w() -> f32 { 7.6 }
fn default_wall_h() -> f32 { 3.8 }
fn default_wall_t() -> f32 { 0.38 }
fn default_fac_w() -> f32 { 4.2 }
fn default_fac_h() -> f32 { 9.5 }
fn default_fac_d() -> f32 { 2.8 }
fn default_cad_lathe_segs() -> u32 { 64 }
fn default_neg_inf() -> f32 { -1e6 }
fn default_pos_inf() -> f32 { 1e6 }
fn default_true() -> bool { true }
fn default_one_u32() -> u32 { 1 }
fn default_gear_teeth() -> u32 { 24 }
fn default_gear_r() -> f32 { 0.5 }
fn default_gear_t() -> f32 { 0.08 }
fn default_gear_bore() -> f32 { 0.10 }
fn default_gear_spokes() -> u32 { 5 }
fn default_gear_rim() -> f32 { 0.08 }
fn default_gear_spoke_w() -> f32 { 0.05 }
fn default_gear_bevel() -> f32 { 0.008 }
fn default_spring_turns() -> f32 { 5.0 }
fn default_spring_r0() -> f32 { 0.12 }
fn default_spring_r1() -> f32 { 0.42 }
fn default_spring_wire() -> f32 { 0.014 }
fn default_spring_steps() -> u32 { 32 }
fn default_spring_sides() -> u32 { 8 }
fn default_blade_len() -> f32 { 0.65 }
fn default_blade_tail() -> f32 { 0.14 }
fn default_blade_bw() -> f32 { 0.07 }
fn default_blade_tw() -> f32 { 0.005 }
fn default_blade_rh() -> f32 { 0.022 }

impl CinemaAssetSpec {
    pub fn build(&self) -> TriMesh {
        match self {
            Self::BeveledBox { size, bevel, segments } => build_beveled_box(*size, *bevel, *segments),
            Self::StudioCyclorama { width, depth, height, curve_radius } => {
                build_studio_cyclorama(*width, *depth, *height, *curve_radius)
            }
            Self::FlutedBackdrop { width, height, depth, flutes } => {
                build_fluted_backdrop(*width, *height, *depth, *flutes)
            }
            Self::SculptedVase { height, radius, segments } => {
                build_sculpted_vase(*height, *radius, *segments)
            }
            Self::JadeBowl { radius, height, segments } => build_jade_bowl(*radius, *height, *segments),
            #[cfg(feature = "full")]
            Self::DrapedCurtain { width, height, folds } => build_draped_curtain(*width, *height, *folds),
            #[cfg(feature = "full")]
            Self::PerfumeFlaconGlass { scale } => {
                build_perfume_flacon_glass().transformed(Mat4::from_scale(Vec3::splat(*scale)))
            }
            #[cfg(feature = "full")]
            Self::PerfumeFlaconLiquid { scale } => {
                build_perfume_flacon_liquid().transformed(Mat4::from_scale(Vec3::splat(*scale)))
            }
            #[cfg(feature = "full")]
            Self::PerfumeFlaconCollar { scale } => {
                build_perfume_flacon_collar().transformed(Mat4::from_scale(Vec3::splat(*scale)))
            }
            #[cfg(feature = "full")]
            Self::PerfumeFlaconCap { scale } => {
                build_perfume_flacon_cap().transformed(Mat4::from_scale(Vec3::splat(*scale)))
            }
            #[cfg(feature = "full")]
            Self::ArchWindowWall { width, height, thickness } => {
                build_arch_window_wall(*width, *height, *thickness).0
            }
            #[cfg(feature = "full")]
            Self::ArchWindowMullions { width, height, thickness } => {
                build_arch_window_wall(*width, *height, *thickness).1
            }
            #[cfg(feature = "full")]
            Self::CyberFacade { width, height, depth, variant } => {
                build_cyber_facade(*width, *height, *depth, *variant)
            }
            #[cfg(not(feature = "full"))]
            Self::DrapedCurtain { .. }
            | Self::PerfumeFlaconGlass { .. }
            | Self::PerfumeFlaconLiquid { .. }
            | Self::PerfumeFlaconCollar { .. }
            | Self::PerfumeFlaconCap { .. }
            | Self::ArchWindowWall { .. }
            | Self::ArchWindowMullions { .. }
            | Self::CyberFacade { .. } => TriMesh::new(),
            Self::Lathe {
                profile,
                segments,
                flute_count,
                flute_amp,
                flute_y_min,
                flute_y_max,
                cap_ends,
            } => build_cad_lathe(
                profile,
                *segments,
                *flute_count,
                *flute_amp,
                *flute_y_min,
                *flute_y_max,
                *cap_ends,
            ),
            Self::SplineLoft {
                stations,
                subdiv_u,
                subdiv_v,
                closed_loop,
                cap_ends,
            } => build_spline_loft(stations, *subdiv_u, *subdiv_v, *closed_loop, *cap_ends),
            Self::InvoluteGear {
                teeth,
                pitch_radius,
                thickness,
                bore_radius,
                spokes,
                rim_width,
                spoke_width,
                bevel,
            } => build_involute_gear(
                *teeth,
                *pitch_radius,
                *thickness,
                *bore_radius,
                *spokes,
                *rim_width,
                *spoke_width,
                *bevel,
            ),
            Self::HelicalSpring {
                turns,
                inner_radius,
                outer_radius,
                height,
                wire_radius,
                steps_per_turn,
                wire_sides,
            } => build_helical_spring(
                *turns,
                *inner_radius,
                *outer_radius,
                *height,
                *wire_radius,
                *steps_per_turn,
                *wire_sides,
            ),
            Self::FacetedBlade {
                length,
                tail_length,
                base_width,
                tip_width,
                ridge_height,
            } => build_faceted_blade(*length, *tail_length, *base_width, *tip_width, *ridge_height),
            Self::SweptTube {
                path,
                radius,
                radius_end,
                segments,
                subdiv,
                closed,
                cap_ends,
            } => build_swept_tube(
                path,
                *radius,
                radius_end.unwrap_or(*radius),
                *segments,
                *subdiv,
                *closed,
                *cap_ends,
            ),
            Self::Extrude2D {
                points,
                height,
                bevel,
            } => build_extrude_2d(points, *height, *bevel),
        }
    }
}

/// Smoothly rounded / chamfered super-box that catches authentic micro-specular edge highlights
/// with 100% aspect-ratio-invariant exact physical bevel radius `r` (zero flat-face normal pillowing
/// even on thin architectural glass sheets, cantilevered slabs, or furniture boards!).
/// Centered at the origin with exact extents `[-size/2, +size/2]`.
pub fn build_beveled_box(size: [f32; 3], bevel_in: f32, segs_in: u32) -> TriMesh {
    let hx = size[0].abs().max(0.005) * 0.5;
    let hy = size[1].abs().max(0.005) * 0.5;
    let hz = size[2].abs().max(0.005) * 0.5;
    let r = bevel_in.clamp(0.001, hx.min(hy).min(hz) * 0.48);
    let inner_ext = Vec3::new((hx - r).max(0.0), (hy - r).max(0.0), (hz - r).max(0.0));

    // Subdivided cube projected onto exact rounded-box SDF using per-axis physical inner extents
    // so the entire central flat face stays strictly planar (normal == exact face normal) while
    // the bevel strip spans strictly `r` meters around every edge and corner with watertight seams!
    let n = segs_in.clamp(2, 12) * 2 + 2;
    let mut mesh = TriMesh::new();

    let faces: [(Vec3, Vec3, Vec3); 6] = [
        (Vec3::Z, Vec3::X, Vec3::Y),
        (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
        (Vec3::X, Vec3::NEG_Z, Vec3::Y),
        (Vec3::NEG_X, Vec3::Z, Vec3::Y),
        (Vec3::Y, Vec3::X, Vec3::NEG_Z),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z),
    ];

    let map_axis_exact = |t: f32, inner: f32, rad: f32| -> f32 {
        let s = t * 2.0 - 1.0; // -1..1
        let a = s.abs();
        let sign = s.signum();
        let edge_frac = 0.28;
        if a <= 1.0 - edge_frac {
            sign * (a / (1.0 - edge_frac)) * inner
        } else {
            let w = (a - (1.0 - edge_frac)) / edge_frac; // 0..1 across exact physical bevel
            // Smoothly accelerates from 0 to rad*sqrt(2) so adjacent faces meet at exact 45 deg
            let arc = (w * PI * 0.5).sin();
            sign * (inner + rad * std::f32::consts::SQRT_2 * (0.25 * w + 0.75 * arc))
        }
    };

    for (normal, right, up) in faces {
        let i_n = inner_ext.dot(normal.abs());
        let i_r = inner_ext.dot(right.abs());
        let i_u = inner_ext.dot(up.abs());
        let base = mesh.vertices.len() as u32;
        for j in 0..=n {
            let v = j as f32 / n as f32;
            for i in 0..=n {
                let u = i as f32 / n as f32;
                let s_r = map_axis_exact(u, i_r, r);
                let s_u = map_axis_exact(v, i_u, r);
                let raw = normal * (i_n + r * std::f32::consts::SQRT_2) + right * s_r + up * s_u;
                let clamped = Vec3::new(
                    raw.x.clamp(-inner_ext.x, inner_ext.x),
                    raw.y.clamp(-inner_ext.y, inner_ext.y),
                    raw.z.clamp(-inner_ext.z, inner_ext.z),
                );
                let mut diff = raw - clamped;
                let dlen = diff.length();
                if dlen > 1e-6 {
                    diff /= dlen;
                } else {
                    diff = normal;
                }
                let p = clamped + diff * r;
                mesh.vertices.push(Vertex::new(p, diff, Vec2::new(u, v)));
            }
        }
        let stride = n + 1;
        for j in 0..n {
            for i in 0..n {
                let a = base + j * stride + i;
                let b = a + 1;
                let c = a + stride + 1;
                let d = a + stride;
                mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
    }
    mesh.bump_generation();
    mesh
}

/// Smooth surface of revolution around +Y axis from a list of `(radius, y)` profile points.
/// Duplicate a profile point to create a crisp crease; single points produce smooth normals.
pub fn revolve_profile(profile: &[(f32, f32)], segments: u32) -> TriMesh {
    let segs = segments.max(6);
    let mut mesh = TriMesh::new();
    if profile.len() < 2 {
        return mesh;
    }

    // Compute 2D profile normals for each point
    let mut p_norms = vec![(1.0f32, 0.0f32); profile.len()];
    for i in 0..profile.len() {
        let prev = if i > 0 { profile[i - 1] } else { profile[i] };
        let next = if i + 1 < profile.len() { profile[i + 1] } else { profile[i] };
        // Check for explicit crease (duplicate point)
        let same_prev = i > 0 && (profile[i].0 - prev.0).abs() < 1e-5 && (profile[i].1 - prev.1).abs() < 1e-5;
        let same_next = i + 1 < profile.len()
            && (profile[i].0 - next.0).abs() < 1e-5
            && (profile[i].1 - next.1).abs() < 1e-5;
        let (dr, dy) = if same_prev && i + 1 < profile.len() {
            (next.0 - profile[i].0, next.1 - profile[i].1)
        } else if same_next && i > 0 {
            (profile[i].0 - prev.0, profile[i].1 - prev.1)
        } else {
            (next.0 - prev.0, next.1 - prev.1)
        };
        // Outward normal for ascending profile (+Y): (dy, -dr)
        let len = (dy * dy + dr * dr).sqrt().max(1e-6);
        p_norms[i] = (dy / len, -dr / len);
    }

    for i in 0..profile.len() {
        let (r, y) = profile[i];
        let (nr, ny) = p_norms[i];
        let v_uv = i as f32 / (profile.len() - 1) as f32;
        for s in 0..=segs {
            let u_uv = s as f32 / segs as f32;
            let ang = u_uv * TAU;
            let ca = ang.cos();
            let sa = ang.sin();
            let pos = Vec3::new(r * ca, y, r * sa);
            let nrm = Vec3::new(nr * ca, ny, nr * sa).normalize_or(Vec3::Y);
            mesh.vertices.push(Vertex::new(pos, nrm, Vec2::new(u_uv, v_uv)));
        }
    }

    let stride = segs + 1;
    for i in 0..profile.len() - 1 {
        // Skip zero-length crease bridge rings and collapsed on-axis pole pairs
        let r0 = profile[i].0.abs();
        let r1 = profile[i + 1].0.abs();
        let d = (profile[i + 1].0 - profile[i].0).hypot(profile[i + 1].1 - profile[i].1);
        if d < 1e-5 || (r0 < 1e-6 && r1 < 1e-6) {
            continue;
        }
        for s in 0..segs {
            let a = (i as u32) * stride + s;
            let b = a + 1;
            let c = a + stride + 1;
            let d_idx = a + stride;
            // Winding for outward-facing +Y ascending profile; skip zero-area pole slivers (r == 0)
            if r1 > 1e-6 {
                mesh.indices.extend_from_slice(&[a, d_idx, c]);
            }
            if r0 > 1e-6 {
                mesh.indices.extend_from_slice(&[a, c, b]);
            }
        }
    }
    mesh.bump_generation();
    mesh
}

/// Seamless photography studio L-sweep cyclorama (floor at y = 0 curving smoothly up to backdrop at -Z).
pub fn build_studio_cyclorama(width: f32, depth: f32, height: f32, curve_radius: f32) -> TriMesh {
    let w = width.max(2.0);
    let d = depth.max(2.0);
    let h = height.max(2.0);
    let r = curve_radius.clamp(0.3, (d * 0.45).min(h * 0.6));

    // Profile in (z, y) from front floor (+d/2, 0) -> curve start -> vertical wall top
    let mut pts: Vec<(f32, f32, Vec3)> = Vec::new();
    let z_front = d * 0.5;
    let z_curve_start = -d * 0.5 + r;
    let floor_steps = 8;
    for i in 0..=floor_steps {
        let t = i as f32 / floor_steps as f32;
        let z = z_front + (z_curve_start - z_front) * t;
        pts.push((z, 0.0, Vec3::Y));
    }
    let arc_steps = 20;
    for i in 1..=arc_steps {
        let theta = (i as f32 / arc_steps as f32) * (PI * 0.5);
        let z = z_curve_start - r * theta.sin();
        let y = r * (1.0 - theta.cos());
        let n = Vec3::new(0.0, theta.cos(), theta.sin()).normalize();
        pts.push((z, y, n));
    }
    let wall_steps = 8;
    let z_back = -d * 0.5;
    for i in 1..=wall_steps {
        let t = i as f32 / wall_steps as f32;
        let y = r + (h - r) * t;
        pts.push((z_back, y, Vec3::Z));
    }

    let mut mesh = TriMesh::new();
    let x_steps = 12u32;
    for (pi, &(z, y, n)) in pts.iter().enumerate() {
        let v = pi as f32 / (pts.len() - 1) as f32;
        for xi in 0..=x_steps {
            let u = xi as f32 / x_steps as f32;
            let x = (u - 0.5) * w;
            mesh.vertices.push(Vertex::new(Vec3::new(x, y, z), n, Vec2::new(u, v)));
        }
    }
    let stride = x_steps + 1;
    for pi in 0..(pts.len() - 1) as u32 {
        for xi in 0..x_steps {
            let a = pi * stride + xi;
            let b = a + 1;
            let c = a + stride + 1;
            let d_i = a + stride;
            mesh.indices.extend_from_slice(&[a, b, c, a, c, d_i]);
        }
    }
    mesh.bump_generation();
    mesh
}

/// Luxury architectural fluted travertine / marble backdrop slab (centered in X, base at y = 0).
pub fn build_fluted_backdrop(width: f32, height: f32, depth: f32, flutes: u32) -> TriMesh {
    let mut mesh = TriMesh::new();
    let base_slab = build_beveled_box([width, height, depth * 0.55], 0.02, 2)
        .transformed(Mat4::from_translation(Vec3::new(0.0, height * 0.5, -depth * 0.25)));
    mesh.append(&base_slab);

    let f_count = flutes.clamp(4, 48);
    let pitch = (width - 0.16) / f_count as f32;
    let rib_r = pitch * 0.40;
    let rib_profile = [
        (0.0, 0.0),
        (rib_r, 0.0),
        (rib_r, 0.0),
        (rib_r, height - 0.03),
        (rib_r * 0.85, height),
        (0.0, height),
    ];
    let rib = revolve_profile(&rib_profile, 16);
    for i in 0..f_count {
        let x = -0.5 * (width - 0.16) + (i as f32 + 0.5) * pitch;
        let inst = rib.transformed(Mat4::from_translation(Vec3::new(x, 0.0, 0.02)));
        mesh.append(&inst);
    }
    mesh.bump_generation();
    mesh
}

/// Luxury beveled crystal perfume bottle — outer sculpted octagonal-beveled glass shell (base at y = 0).
pub fn build_perfume_flacon_glass() -> TriMesh {
    // High-craft faceted cylindrical-tapered crystal flacon with concave punt base & thick glass shoulders!
    let profile: &[(f32, f32)] = &[
        (0.000, 0.045), // Concave glass punt center (authentic luxury bottle detail!)
        (0.145, 0.035),
        (0.240, 0.006),
        (0.268, 0.000), // Resting base ring
        (0.305, 0.004),
        (0.326, 0.022), // Soft bottom bevel
        (0.335, 0.055),
        (0.352, 0.420), // Subtle elegant upward taper
        (0.350, 0.565),
        (0.338, 0.610), // Sculpted rounded crystal shoulder
        (0.302, 0.652),
        (0.235, 0.682),
        (0.148, 0.705),
        (0.118, 0.722), // Bottle neck
        (0.116, 0.820),
        (0.128, 0.835),
        (0.128, 0.855),
        (0.088, 0.855),
        (0.000, 0.850),
    ];
    // 16 subtle facets catch gorgeous studio softbox vertical highlights!
    let mut mesh = revolve_profile(profile, 48);
    // Slightly flatten front & back Z to give classic haute-parfumerie oval-rectangle silhouette!
    for v in &mut mesh.vertices {
        let z_squish = 0.68;
        v.position[2] *= z_squish;
        v.normal[2] /= z_squish;
        let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y);
        v.normal = n.to_array();
    }
    mesh.bump_generation();
    mesh
}

/// Inner perfume amber/rose liquid volume (inset cleanly inside thick crystal bottom & walls!).
pub fn build_perfume_flacon_liquid() -> TriMesh {
    let profile: &[(f32, f32)] = &[
        (0.000, 0.125), // Thick solid crystal glass floor beneath liquid!
        (0.240, 0.125),
        (0.278, 0.140),
        (0.294, 0.175),
        (0.304, 0.515),
        (0.298, 0.555), // Curved liquid meniscus at top!
        (0.270, 0.566),
        (0.160, 0.562),
        (0.000, 0.560),
    ];
    let mut mesh = revolve_profile(profile, 44);
    for v in &mut mesh.vertices {
        let z_squish = 0.66;
        v.position[2] *= z_squish;
        v.normal[2] /= z_squish;
        let n = Vec3::from_array(v.normal).normalize_or(Vec3::Y);
        v.normal = n.to_array();
    }
    mesh.bump_generation();
    mesh
}

/// Stepped brushed-gold luxury neck collar + micro-atomizer spray nozzle + embossed front plaque.
pub fn build_perfume_flacon_collar() -> TriMesh {
    let collar_profile: &[(f32, f32)] = &[
        (0.000, 0.708),
        (0.132, 0.708),
        (0.140, 0.715),
        (0.140, 0.750),
        (0.132, 0.756),
        (0.132, 0.768), // Fine recessed collar groove
        (0.142, 0.774),
        (0.142, 0.858),
        (0.134, 0.868),
        (0.095, 0.870), // Atomizer shoulder
        (0.092, 0.882),
        (0.092, 0.965), // Spray head cylinder
        (0.085, 0.975),
        (0.000, 0.976),
    ];
    let mut mesh = revolve_profile(collar_profile, 48);
    // Add recessed brushed-gold couture front label plaque on +Z face of bottle!
    let plaque = build_beveled_box([0.36, 0.24, 0.022], 0.007, 3)
        .transformed(Mat4::from_translation(Vec3::new(0.0, 0.365, 0.236)));
    mesh.append(&plaque);
    // Add matching delicate gold base trim ring
    let trim_profile: &[(f32, f32)] = &[
        (0.320, 0.002),
        (0.336, 0.006),
        (0.338, 0.020),
        (0.325, 0.024),
    ];
    let mut trim = revolve_profile(trim_profile, 48);
    for v in &mut trim.vertices {
        v.position[2] *= 0.68;
        v.normal[2] /= 0.68;
        v.normal = Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array();
    }
    mesh.append(&trim);
    mesh.bump_generation();
    mesh
}

/// Heavy faceted obsidian / brushed metal luxury geometric perfume cap (placed beside or atop bottle).
pub fn build_perfume_flacon_cap() -> TriMesh {
    let mut cap = build_beveled_box([0.34, 0.28, 0.26], 0.026, 4)
        .transformed(Mat4::from_translation(Vec3::new(0.0, 0.14, 0.0)));
    // Add top recessed bevel crown
    let crown = build_beveled_box([0.26, 0.035, 0.19], 0.008, 3)
        .transformed(Mat4::from_translation(Vec3::new(0.0, 0.285, 0.0)));
    cap.append(&crown);
    cap.bump_generation();
    cap
}

/// Sculpted minimalist gallery ceramic vase with smooth high-res curve (base at y = 0).
pub fn build_sculpted_vase(height: f32, radius: f32, segments: u32) -> TriMesh {
    let h = height.max(0.1);
    let r = radius.max(0.05);
    let mut profile = Vec::with_capacity(34);
    profile.push((0.0, 0.0));
    profile.push((r * 0.56, 0.0));
    for i in 0..=24 {
        let t = i as f32 / 24.0;
        let y = h * (0.02 + 0.98 * t);
        // Smooth sculptural amphora / Nordic stoneware curve
        let belly = (t * PI * 1.12).sin().max(0.0).powf(0.85) * 0.52;
        let taper = 0.54 - 0.16 * t + 0.08 * ((t - 0.82).max(0.0) / 0.18).powf(1.6);
        let rad = r * (taper + belly * (1.0 - t * 0.35));
        profile.push((rad, y));
    }
    let top_r = profile.last().unwrap().0;
    profile.push((top_r * 0.86, h));
    profile.push((top_r * 0.78, h * 0.88));
    profile.push((0.0, h * 0.82));
    revolve_profile(&profile, segments)
}

/// Thick translucent sculptural Jade SSS bowl (base at y = 0).
pub fn build_jade_bowl(radius: f32, height: f32, segments: u32) -> TriMesh {
    let r = radius.max(0.05);
    let h = height.max(0.04);
    let profile = [
        (0.0, 0.0),
        (r * 0.45, 0.0),
        (r * 0.50, h * 0.08),
        (r * 0.78, h * 0.32),
        (r * 0.96, h * 0.68),
        (r * 1.00, h * 0.94),
        (r * 0.96, h),
        (r * 0.89, h * 0.98),
        (r * 0.84, h * 0.74),
        (r * 0.64, h * 0.36),
        (r * 0.35, h * 0.18),
        (0.0, h * 0.16),
    ];
    revolve_profile(&profile, segments)
}

/// Organic floor-to-ceiling pleated linen/velvet architectural curtain (base at y = 0).
pub fn build_draped_curtain(width: f32, height: f32, folds: u32) -> TriMesh {
    let mut mesh = TriMesh::new();
    let nx = folds.clamp(3, 24) * 8;
    let ny = 24u32;
    let freq = folds.clamp(3, 24) as f32 * PI;

    for j in 0..=ny {
        let v = j as f32 / ny as f32;
        let y = v * height;
        // Slightly fuller drape near the floor, tighter gathers near ceiling rod
        let amp = 0.065 + (1.0 - v) * 0.045;
        let sway = (v * PI).sin() * 0.04;
        for i in 0..=nx {
            let u = i as f32 / nx as f32;
            let x = (u - 0.5) * width;
            let z = (u * freq).sin() * amp + (u * freq * 0.37 + 1.1).cos() * (amp * 0.25) + sway;
            let dz_dx = ((u * freq).cos() * freq * amp / width)
                - ((u * freq * 0.37 + 1.1).sin() * freq * 0.37 * amp * 0.25 / width);
            let n = Vec3::new(-dz_dx, 0.0, 1.0).normalize_or(Vec3::Z);
            mesh.vertices.push(Vertex::new(Vec3::new(x, y, z), n, Vec2::new(u, v)));
        }
    }
    let stride = nx + 1;
    for j in 0..ny {
        for i in 0..nx {
            let a = j * stride + i;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    mesh.bump_generation();
    mesh
}

/// Thick architectural gallery wall with 3 tall floor-to-ceiling window reveals (left) + dark-bronze
/// mullions and vertical sunlight louvers (right) that carve golden Nishita sun into crisp God Rays!
/// Wall lies along X, spans `y = 0..height`, centered at `z = 0`.
pub fn build_arch_window_wall(width: f32, height: f32, thickness: f32) -> (TriMesh, TriMesh) {
    let mut wall = TriMesh::new();
    let mut mullions = TriMesh::new();

    let w = width.max(3.0);
    let h = height.max(2.5);
    let t = thickness.max(0.2);

    // Solid bottom sill & top lintel beams
    let sill_h = 0.34;
    let lintel_h = 0.42;
    let win_h = h - sill_h - lintel_h;
    let win_y_mid = sill_h + win_h * 0.5;

    wall.append(
        &build_beveled_box([w, sill_h, t], 0.015, 2)
            .transformed(Mat4::from_translation(Vec3::new(0.0, sill_h * 0.5, 0.0))),
    );
    wall.append(
        &build_beveled_box([w, lintel_h, t], 0.015, 2)
            .transformed(Mat4::from_translation(Vec3::new(0.0, h - lintel_h * 0.5, 0.0))),
    );

    // 4 vertical structural plaster piers creating 3 generous tall gallery windows!
    let pier_w = 0.44;
    let bays = 3usize;
    let bay_w = (w - pier_w * (bays as f32 + 1.0)) / bays as f32;
    for i in 0..=bays {
        let x = -w * 0.5 + pier_w * 0.5 + (i as f32) * (pier_w + bay_w);
        wall.append(
            &build_beveled_box([pier_w, win_h + 0.02, t], 0.015, 2)
                .transformed(Mat4::from_translation(Vec3::new(x, win_y_mid, 0.0))),
        );
    }

    // Slender dark-bronze window frames + horizontal transoms + angled sunlight louver slats!
    for b in 0..bays {
        let cx = -w * 0.5 + pier_w + bay_w * 0.5 + (b as f32) * (pier_w + bay_w);
        // Perimeter thin bronze frame
        mullions.append(
            &build_beveled_box([bay_w, 0.055, 0.08], 0.008, 2)
                .transformed(Mat4::from_translation(Vec3::new(cx, sill_h + 0.028, 0.0))),
        );
        mullions.append(
            &build_beveled_box([bay_w, 0.055, 0.08], 0.008, 2)
                .transformed(Mat4::from_translation(Vec3::new(cx, h - lintel_h - 0.028, 0.0))),
        );
        // Center vertical mullion
        mullions.append(
            &build_beveled_box([0.045, win_h, 0.07], 0.006, 2)
                .transformed(Mat4::from_translation(Vec3::new(cx, win_y_mid, 0.0))),
        );
        // Two architectural horizontal transoms
        for frac in [0.35f32, 0.72f32] {
            let ty = sill_h + win_h * frac;
            mullions.append(
                &build_beveled_box([bay_w, 0.04, 0.065], 0.006, 2)
                    .transformed(Mat4::from_translation(Vec3::new(cx, ty, 0.0))),
            );
        }
        // Subtle exterior architectural sun-shading fins on upper third to sculpt crisp God Ray shafts!
        for k in 0..3 {
            let fy = sill_h + win_h * (0.77 + k as f32 * 0.075);
            mullions.append(
                &build_beveled_box([bay_w, 0.028, 0.22], 0.004, 2)
                    .transformed(Mat4::from_translation(Vec3::new(cx, fy, -t * 0.35))),
            );
        }
    }

    wall.bump_generation();
    mullions.bump_generation();
    (wall, mullions)
}

/// Multi-story layered brutalist/cyberpunk urban facade block (base at y = 0, front face at +Z = +depth/2).
pub fn build_cyber_facade(width: f32, height: f32, depth: f32, variant: u32) -> TriMesh {
    let mut mesh = TriMesh::new();
    let w = width.max(2.0);
    let h = height.max(4.0);
    let d = depth.max(1.2);

    // Core structural block
    mesh.append(
        &build_beveled_box([w, h, d], 0.04, 2)
            .transformed(Mat4::from_translation(Vec3::new(0.0, h * 0.5, 0.0))),
    );

    // Ground-floor rain awning overhang
    let awning_y = 2.65 + (variant % 3) as f32 * 0.25;
    mesh.append(
        &build_beveled_box([w * 0.96, 0.16, 0.85], 0.02, 2)
            .transformed(Mat4::from_translation(Vec3::new(0.0, awning_y, d * 0.5 + 0.38))),
    );

    // Vertical structural concrete pilasters
    for side in [-1.0f32, 1.0] {
        mesh.append(
            &build_beveled_box([0.36, h, 0.30], 0.025, 2).transformed(Mat4::from_translation(
                Vec3::new(side * (w * 0.5 - 0.18), h * 0.5, d * 0.5 + 0.10),
            )),
        );
    }

    // Horizontal story ledges + AC condenser units + pipe conduit
    let floors = ((h - 2.8) / 2.2).floor() as u32;
    for f in 0..floors {
        let fy = 3.4 + f as f32 * 2.2;
        mesh.append(
            &build_beveled_box([w * 0.92, 0.18, 0.34], 0.02, 2)
                .transformed(Mat4::from_translation(Vec3::new(0.0, fy, d * 0.5 + 0.14))),
        );
        // Exterior HVAC box alternating left/right
        let ac_x = if (f + variant).is_multiple_of(2) { -w * 0.26 } else { w * 0.24 };
        mesh.append(
            &build_beveled_box([0.72, 0.52, 0.44], 0.025, 2).transformed(Mat4::from_translation(
                Vec3::new(ac_x, fy + 0.35, d * 0.5 + 0.22),
            )),
        );
    }

    // Vertical steel rain pipe along one side
    let pipe_x = if variant.is_multiple_of(2) { w * 0.38 } else { -w * 0.38 };
    let pipe_prof = [(0.055, 0.0), (0.055, h - 0.4)];
    mesh.append(
        &revolve_profile(&pipe_prof, 10)
            .transformed(Mat4::from_translation(Vec3::new(pipe_x, 0.0, d * 0.5 + 0.20))),
    );

    mesh.bump_generation();
    mesh
}

// ============================================================================
// Native Industrial CAD Primitives (Lathe, SplineLoft, InvoluteGear, HelicalSpring, FacetedBlade)
// ============================================================================

/// Precision surface of revolution around +Y with optional sinusoidal coin-edge / knurled fluting
/// and automatic watertight bottom/top caps.
pub fn build_cad_lathe(
    profile_in: &[[f32; 2]],
    segments: u32,
    flute_count: u32,
    flute_amp: f32,
    flute_y_min: f32,
    flute_y_max: f32,
    cap_ends: bool,
) -> TriMesh {
    if profile_in.len() < 2 {
        return TriMesh::new();
    }
    let mut prof: Vec<(f32, f32)> = Vec::with_capacity(profile_in.len() + 4);
    let first = profile_in[0];
    let last = *profile_in.last().unwrap();
    if cap_ends && first[0].abs() > 1e-4 {
        prof.push((0.0, first[1]));
        prof.push((first[0].max(0.0), first[1]));
    }
    for &[r, y] in profile_in {
        if r.is_finite() && y.is_finite() {
            prof.push((r.max(0.0), y));
        }
    }
    if cap_ends && last[0].abs() > 1e-4 {
        prof.push((last[0].max(0.0), last[1]));
        prof.push((0.0, last[1]));
    }
    if prof.len() < 2 {
        return TriMesh::new();
    }

    let min_segs = if flute_count > 0 {
        (flute_count * 4).clamp(24, 512)
    } else {
        8
    };
    let segs = segments.clamp(min_segs, 512);
    let mut mesh = revolve_profile(&prof, segs);

    if flute_count > 0 && flute_amp.abs() > 1e-6 {
        let f_cnt = flute_count as f32;
        let y_lo = flute_y_min.min(flute_y_max);
        let y_hi = flute_y_min.max(flute_y_max);
        let feather = ((y_hi - y_lo) * 0.12).clamp(1e-4, 0.05);
        for v in &mut mesh.vertices {
            let p = Vec3::from_array(v.position);
            let r = p.x.hypot(p.z);
            if r > 1e-4 && p.y >= y_lo && p.y <= y_hi {
                let edge_w = ((p.y - y_lo) / feather)
                    .min((y_hi - p.y) / feather)
                    .clamp(0.0, 1.0);
                let ang = p.z.atan2(p.x);
                let wave = (ang * f_cnt).sin();
                let dr = flute_amp * wave * edge_w;
                let scale = (r + dr).max(1e-4) / r;
                v.position[0] = p.x * scale;
                v.position[2] = p.z * scale;
                // Analytical azimuthal perturbation for crisp metallic flute speculars!
                let d_dr_dtheta = flute_amp * f_cnt * (ang * f_cnt).cos() * edge_w;
                let slope = d_dr_dtheta / r.max(1e-4);
                let tx = -ang.sin();
                let tz = ang.cos();
                let n = Vec3::from_array(v.normal) - Vec3::new(tx, 0.0, tz) * slope;
                v.normal = n.normalize_or(Vec3::Y).to_array();
            }
        }
    }
    mesh.recompute_tangents();
    mesh.bump_generation();
    mesh
}

fn catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// Class-A multi-station Catmull-Rom surface loft (hypercar shells, sculpted watch lugs, straps, fuselages).
pub fn build_spline_loft(
    stations_in: &[Vec<[f32; 3]>],
    subdiv_u: u32,
    subdiv_v: u32,
    closed_loop: bool,
    cap_ends: bool,
) -> TriMesh {
    if stations_in.len() < 2 {
        return TriMesh::new();
    }
    let ring_len = stations_in[0].len();
    if ring_len < 3 || stations_in.iter().any(|s| s.len() != ring_len) {
        return TriMesh::new();
    }
    let raw: Vec<Vec<Vec3>> = stations_in
        .iter()
        .map(|st| st.iter().map(|&p| Vec3::from_array(p)).collect())
        .collect();

    // 1. Cross-section Catmull-Rom refinement (subdiv_v)
    let sv = subdiv_v.clamp(1, 8) as usize;
    let refined_rings: Vec<Vec<Vec3>> = if sv == 1 {
        raw
    } else {
        raw.iter()
            .map(|ring| {
                let m = ring.len();
                let segs = if closed_loop { m } else { m - 1 };
                let mut out = Vec::with_capacity(segs * sv + 1);
                for i in 0..segs {
                    let get = |idx: isize| -> Vec3 {
                        if closed_loop {
                            ring[idx.rem_euclid(m as isize) as usize]
                        } else {
                            ring[idx.clamp(0, (m - 1) as isize) as usize]
                        }
                    };
                    let p0 = get(i as isize - 1);
                    let p1 = get(i as isize);
                    let p2 = get(i as isize + 1);
                    let p3 = get(i as isize + 2);
                    for k in 0..sv {
                        out.push(catmull_rom(p0, p1, p2, p3, k as f32 / sv as f32));
                    }
                }
                if !closed_loop {
                    out.push(*ring.last().unwrap());
                }
                out
            })
            .collect()
    };

    // 2. Longitudinal Catmull-Rom refinement (subdiv_u)
    let su = subdiv_u.clamp(1, 8) as usize;
    let n_st = refined_rings.len();
    let cols = refined_rings[0].len();
    let grid: Vec<Vec<Vec3>> = if su == 1 {
        refined_rings
    } else {
        let mut out = Vec::with_capacity((n_st - 1) * su + 1);
        for i in 0..(n_st - 1) {
            let i0 = i.saturating_sub(1);
            let i1 = i;
            let i2 = i + 1;
            let i3 = (i + 2).min(n_st - 1);
            for k in 0..su {
                let t = k as f32 / su as f32;
                let row: Vec<Vec3> = (0..cols)
                    .map(|j| {
                        catmull_rom(
                            refined_rings[i0][j],
                            refined_rings[i1][j],
                            refined_rings[i2][j],
                            refined_rings[i3][j],
                            t,
                        )
                    })
                    .collect();
                out.push(row);
            }
        }
        out.push(refined_rings[n_st - 1].clone());
        out
    };

    let rows = grid.len();
    let mut mesh = TriMesh::new();
    let cols_emit = if closed_loop { cols + 1 } else { cols };
    for (r, ring) in grid.iter().enumerate() {
        let v_uv = r as f32 / (rows - 1).max(1) as f32;
        for c in 0..cols_emit {
            let p = ring[c % cols];
            let u_uv = c as f32 / (cols_emit - 1).max(1) as f32;
            mesh.vertices.push(Vertex::new(p, Vec3::Y, Vec2::new(u_uv, v_uv)));
        }
    }
    let stride = cols_emit as u32;
    for r in 0..(rows - 1) as u32 {
        for c in 0..(cols_emit - 1) as u32 {
            let a = r * stride + c;
            let b = a + 1;
            let d = a + stride;
            let e = d + 1;
            mesh.indices.extend_from_slice(&[a, b, e, a, e, d]);
        }
    }

    if cap_ends && closed_loop && cols >= 3 {
        for (is_end, ring) in [(false, &grid[0]), (true, &grid[rows - 1])] {
            let center = ring.iter().copied().fold(Vec3::ZERO, |a, b| a + b) / cols as f32;
            let c_idx = mesh.vertices.len() as u32;
            mesh.vertices
                .push(Vertex::new(center, Vec3::Y, Vec2::new(0.5, 0.5)));
            let ring_base = mesh.vertices.len() as u32;
            for (j, &p) in ring.iter().enumerate() {
                let ang = (j as f32 / cols as f32) * TAU;
                mesh.vertices.push(Vertex::new(
                    p,
                    Vec3::Y,
                    Vec2::new(0.5 + 0.5 * ang.cos(), 0.5 + 0.5 * ang.sin()),
                ));
            }
            for j in 0..cols as u32 {
                let jn = (j + 1) % cols as u32;
                if is_end {
                    mesh.indices
                        .extend_from_slice(&[c_idx, ring_base + j, ring_base + jn]);
                } else {
                    mesh.indices
                        .extend_from_slice(&[c_idx, ring_base + jn, ring_base + j]);
                }
            }
        }
    }

    mesh.recalculate_normals_outward();
    mesh.bump_generation();
    mesh
}

/// True chamfered involute-toothed multi-spoke skeletonized mechanical gear (centered at origin, axis +Y).
#[allow(clippy::too_many_arguments)]
pub fn build_involute_gear(
    teeth_in: u32,
    pitch_radius_in: f32,
    thickness_in: f32,
    bore_radius_in: f32,
    spokes_in: u32,
    rim_width_in: f32,
    spoke_width_in: f32,
    bevel_in: f32,
) -> TriMesh {
    let teeth = teeth_in.clamp(6, 120);
    let pr = pitch_radius_in.max(0.02);
    let thick = thickness_in.max(0.004);
    let half_t = thick * 0.5;
    let module = (2.0 * pr) / teeth as f32;
    let addendum = 0.92 * module;
    let dedendum = 1.12 * module;
    let r_out = pr + addendum;
    let r_root = (pr - dedendum).max(pr * 0.55);
    let bev = bevel_in.clamp(0.0, (half_t * 0.35).min(addendum * 0.45));

    let pts_per_tooth = 6usize;
    let total_outer = teeth as usize * pts_per_tooth;
    let pitch_ang = TAU / teeth as f32;
    let mut outer_xy: Vec<[f32; 2]> = Vec::with_capacity(total_outer);
    for t in 0..teeth {
        let a0 = t as f32 * pitch_ang;
        let profile_fracs: [(f32, f32); 6] = [
            (0.00, r_root),
            (0.18, r_root),
            (0.28, pr),
            (0.36, r_out),
            (0.54, r_out),
            (0.62, pr),
        ];
        for (df, rad) in profile_fracs {
            let ang = a0 + df * pitch_ang;
            outer_xy.push([rad * ang.cos(), rad * ang.sin()]);
        }
    }

    let r_inner_rim = if spokes_in > 0 {
        (r_root - rim_width_in.max(module * 0.8)).max(bore_radius_in + 0.04 * pr)
    } else {
        bore_radius_in.clamp(0.005, r_root * 0.85)
    };
    let r_hub_outer = (bore_radius_in + rim_width_in.max(pr * 0.12)).min(r_inner_rim * 0.92);

    let extrude_annulus = |outer: &[[f32; 2]], inner_r: f32, y_bot: f32, y_top: f32, b: f32| -> TriMesh {
        let n = outer.len();
        let mut m = TriMesh::new();
        let layers: [(f32, f32, f32); 4] = [
            (y_bot, -b * 0.7, b * 0.7),
            (y_bot + b, 0.0, 0.0),
            (y_top - b, 0.0, 0.0),
            (y_top, -b * 0.7, b * 0.7),
        ];
        let mut o_rings = Vec::with_capacity(4);
        let mut i_rings = Vec::with_capacity(4);
        for &(y, dr_out, dr_in) in &layers {
            let mut or = Vec::with_capacity(n);
            let mut ir = Vec::with_capacity(n);
            for &[x, z] in outer {
                let r = x.hypot(z).max(1e-5);
                let s = (r + dr_out).max(1e-4) / r;
                or.push(Vec3::new(x * s, y, z * s));
                let ang = z.atan2(x);
                let ri = (inner_r + dr_in).max(1e-4);
                ir.push(Vec3::new(ri * ang.cos(), y, ri * ang.sin()));
            }
            o_rings.push(or);
            i_rings.push(ir);
        }

        let mut push_quad = |p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3| {
            let nrm = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Y);
            let base = m.vertices.len() as u32;
            m.vertices.push(Vertex::new(p0, nrm, Vec2::new(0.0, 0.0)));
            m.vertices.push(Vertex::new(p1, nrm, Vec2::new(1.0, 0.0)));
            m.vertices.push(Vertex::new(p2, nrm, Vec2::new(1.0, 1.0)));
            m.vertices.push(Vertex::new(p3, nrm, Vec2::new(0.0, 1.0)));
            m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        };

        for li in 0..3 {
            for k in 0..n {
                let kn = (k + 1) % n;
                push_quad(o_rings[li][k], o_rings[li + 1][k], o_rings[li + 1][kn], o_rings[li][kn]);
                push_quad(i_rings[li][kn], i_rings[li + 1][kn], i_rings[li + 1][k], i_rings[li][k]);
            }
        }
        for k in 0..n {
            let kn = (k + 1) % n;
            push_quad(o_rings[3][k], i_rings[3][k], i_rings[3][kn], o_rings[3][kn]);
            push_quad(i_rings[0][k], o_rings[0][k], o_rings[0][kn], i_rings[0][kn]);
        }
        m.bump_generation();
        m
    };

    let mut mesh = extrude_annulus(&outer_xy, r_inner_rim, -half_t, half_t, bev);

    if spokes_in > 0 && r_inner_rim > r_hub_outer + 1e-3 {
        let hub_segs = 32usize;
        let hub_outer: Vec<[f32; 2]> = (0..hub_segs)
            .map(|k| {
                let a = (k as f32 / hub_segs as f32) * TAU;
                [r_hub_outer * a.cos(), r_hub_outer * a.sin()]
            })
            .collect();
        let bore_r = bore_radius_in.clamp(0.003, r_hub_outer * 0.88);
        mesh.append(&extrude_annulus(&hub_outer, bore_r, -half_t * 1.15, half_t * 1.15, bev));

        let n_sp = spokes_in.clamp(2, 12);
        let sp_len = (r_inner_rim - r_hub_outer) + 0.03 * pr;
        let sp_mid = (r_hub_outer + r_inner_rim) * 0.5;
        let sp_w = spoke_width_in.clamp(0.01 * pr, pr * 0.35);
        let spoke_box = build_beveled_box([sp_len, thick * 0.84, sp_w], bev.max(0.002), 2);
        for si in 0..n_sp {
            let ang = (si as f32 / n_sp as f32) * TAU;
            let mat = Mat4::from_rotation_y(-ang) * Mat4::from_translation(Vec3::new(sp_mid, 0.0, 0.0));
            mesh.append(&spoke_box.transformed(mat));
        }
    }

    mesh.recompute_tangents();
    mesh.bump_generation();
    mesh
}

/// 3D Archimedean spiral (flat watch hairspring when `height == 0`) or 3D helical coil spring (`height > 0`),
/// swept cleanly using rotation-minimizing framing with closed watertight end caps.
pub fn build_helical_spring(
    turns: f32,
    inner_radius: f32,
    outer_radius: f32,
    height: f32,
    wire_radius: f32,
    steps_per_turn: u32,
    wire_sides: u32,
) -> TriMesh {
    let t_cnt = turns.clamp(0.25, 40.0);
    let spt = steps_per_turn.clamp(8, 96);
    let total_steps = ((t_cnt * spt as f32).ceil() as usize).max(8);
    let sides = wire_sides.clamp(4, 32) as usize;
    let wr = wire_radius.max(0.001);
    let r0 = inner_radius.max(wr * 1.5);
    let r1 = outer_radius.max(wr * 1.5);

    let mut spine = Vec::with_capacity(total_steps + 1);
    for i in 0..=total_steps {
        let u = i as f32 / total_steps as f32;
        let ang = u * t_cnt * TAU;
        let r = r0 + (r1 - r0) * u;
        let y = (u - 0.5) * height;
        spine.push(Vec3::new(r * ang.cos(), y, r * ang.sin()));
    }

    let mut stations: Vec<Vec<[f32; 3]>> = Vec::with_capacity(spine.len());
    let mut prev_t = (spine[1] - spine[0]).normalize_or(Vec3::X);
    let up_hint = if prev_t.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let mut cur_n = prev_t.cross(up_hint).normalize_or(Vec3::Z);

    for i in 0..spine.len() {
        let tang = if i == 0 {
            (spine[1] - spine[0]).normalize_or(prev_t)
        } else if i + 1 == spine.len() {
            (spine[i] - spine[i - 1]).normalize_or(prev_t)
        } else {
            (spine[i + 1] - spine[i - 1]).normalize_or(prev_t)
        };
        cur_n = (cur_n - tang * cur_n.dot(tang)).normalize_or(cur_n);
        let cur_b = tang.cross(cur_n).normalize_or(Vec3::Y);
        prev_t = tang;

        let mut ring = Vec::with_capacity(sides);
        for s in 0..sides {
            let a = (s as f32 / sides as f32) * TAU;
            let p = spine[i] + (cur_n * a.cos() + cur_b * a.sin()) * wr;
            ring.push(p.to_array());
        }
        stations.push(ring);
    }

    build_spline_loft(&stations, 1, 1, true, true)
}

/// 4-faceted diamond-ridge tapered blade (haute-horlogerie Dauphine watch hand / architectural fin).
/// Points along +X from `-tail_length` to `+length`, centered at pivot `(0, 0, 0)`, ridge along +Y/-Y.
pub fn build_faceted_blade(
    length_in: f32,
    tail_length_in: f32,
    base_width_in: f32,
    tip_width_in: f32,
    ridge_height_in: f32,
) -> TriMesh {
    let len = length_in.max(0.02);
    let tail = tail_length_in.max(0.005);
    let bw = base_width_in.max(0.004) * 0.5;
    let tw = tip_width_in.clamp(0.0005, bw * 0.9);
    let rh = ridge_height_in.max(0.002);

    let v_tail = Vec3::new(-tail, 0.0, 0.0);
    let v_tip_r = Vec3::new(len, 0.0, tw * 0.5);
    let v_tip_l = Vec3::new(len, 0.0, -tw * 0.5);
    let v_tip_t = Vec3::new(len, rh * 0.14, 0.0);
    let v_tip_b = Vec3::new(len, -rh * 0.14, 0.0);

    let v_top = Vec3::new(0.0, rh, 0.0);
    let v_bot = Vec3::new(0.0, -rh * 0.45, 0.0);
    let v_right = Vec3::new(0.0, 0.0, bw);
    let v_left = Vec3::new(0.0, 0.0, -bw);

    let mut mesh = TriMesh::new();
    let mut add_tri = |a: Vec3, b: Vec3, c: Vec3| {
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let base = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex::new(a, n, Vec2::new(0.0, 0.0)));
        mesh.vertices.push(Vertex::new(b, n, Vec2::new(1.0, 0.0)));
        mesh.vertices.push(Vertex::new(c, n, Vec2::new(0.5, 1.0)));
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
    };

    add_tri(v_tail, v_top, v_right);
    add_tri(v_tail, v_left, v_top);
    add_tri(v_tail, v_right, v_bot);
    add_tri(v_tail, v_bot, v_left);

    add_tri(v_top, v_tip_t, v_tip_r);
    add_tri(v_top, v_tip_r, v_right);

    add_tri(v_left, v_tip_l, v_tip_t);
    add_tri(v_left, v_tip_t, v_top);

    add_tri(v_right, v_tip_r, v_tip_b);
    add_tri(v_right, v_tip_b, v_bot);

    add_tri(v_bot, v_tip_b, v_tip_l);
    add_tri(v_bot, v_tip_l, v_left);

    let v_tip_end = Vec3::new(len + tw * 0.5, 0.0, 0.0);
    add_tri(v_tip_end, v_tip_r, v_tip_t);
    add_tri(v_tip_end, v_tip_t, v_tip_l);
    add_tri(v_tip_end, v_tip_l, v_tip_b);
    add_tri(v_tip_end, v_tip_b, v_tip_r);

    if mesh.signed_volume() < 0.0 {
        for tri in mesh.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
        for v in &mut mesh.vertices {
            v.normal = [-v.normal[0], -v.normal[1], -v.normal[2]];
        }
    }
    mesh.recompute_tangents();
    mesh.bump_generation();
    mesh
}

/// Smooth Bishop parallel-transport circular tube swept along a 3D Catmull-Rom path.
/// Supports radius taper (`r0 -> r1`), closed torus-like loops, and watertight end caps.
pub fn build_swept_tube(
    raw_path: &[[f32; 3]],
    r0: f32,
    r1: f32,
    segments: u32,
    subdiv: u32,
    closed: bool,
    cap_ends: bool,
) -> TriMesh {
    let mut ctrl: Vec<Vec3> = raw_path
        .iter()
        .map(|&p| Vec3::from_array(p))
        .filter(|p| p.is_finite())
        .collect();
    ctrl.dedup_by(|a, b| (*a - *b).length_squared() < 1e-10);
    if ctrl.len() < 2 {
        return TriMesh::new();
    }
    let segs = segments.clamp(6, 96) as usize;
    let sub = subdiv.clamp(1, 16) as usize;
    let r_start = r0.max(1e-4);
    let r_end = r1.max(1e-4);

    // Optional Catmull-Rom path subdivision
    let pts: Vec<Vec3> = if sub > 1 && ctrl.len() >= 3 {
        let n = ctrl.len();
        let seg_count = if closed { n } else { n - 1 };
        let mut out = Vec::with_capacity(seg_count * sub + 1);
        let at = |idx: isize| -> Vec3 {
            if closed {
                ctrl[idx.rem_euclid(n as isize) as usize]
            } else {
                ctrl[idx.clamp(0, (n - 1) as isize) as usize]
            }
        };
        for i in 0..seg_count {
            let p0 = at(i as isize - 1);
            let p1 = at(i as isize);
            let p2 = at(i as isize + 1);
            let p3 = at(i as isize + 2);
            for k in 0..sub {
                let t = k as f32 / sub as f32;
                let t2 = t * t;
                let t3 = t2 * t;
                let pos = 0.5
                    * ((2.0 * p1)
                        + (-p0 + p2) * t
                        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
                out.push(pos);
            }
        }
        if !closed {
            out.push(*ctrl.last().unwrap());
        }
        out
    } else {
        ctrl
    };

    let n = pts.len();
    if n < 2 {
        return TriMesh::new();
    }
    // Cumulative arc-length for smooth radius taper and UV V coordinate
    let mut arc = vec![0.0f32; n];
    for i in 1..n {
        arc[i] = arc[i - 1] + (pts[i] - pts[i - 1]).length();
    }
    let total_len = (arc[n - 1] + if closed { (pts[0] - pts[n - 1]).length() } else { 0.0 }).max(1e-5);

    // Bishop parallel-transport frame (zero artificial twist through 3D curves!)
    let tangents: Vec<Vec3> = (0..n)
        .map(|i| {
            let prev = if i == 0 { if closed { pts[n - 1] } else { pts[0] } } else { pts[i - 1] };
            let next = if i + 1 == n { if closed { pts[0] } else { pts[n - 1] } } else { pts[i + 1] };
            (next - prev).normalize_or(Vec3::Y)
        })
        .collect();

    let t0 = tangents[0];
    let up_ref = if t0.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let mut normal = t0.cross(up_ref).normalize_or(Vec3::X);

    let mut mesh = TriMesh::new();
    for i in 0..n {
        let t = tangents[i];
        if i > 0 {
            let prev_t = tangents[i - 1];
            let axis = prev_t.cross(t);
            let sin_a = axis.length();
            if sin_a > 1e-6 {
                let cos_a = prev_t.dot(t).clamp(-1.0, 1.0);
                let ang = sin_a.atan2(cos_a);
                normal = (bary_math::Quat::from_axis_angle(axis / sin_a, ang) * normal)
                    .normalize_or(normal);
            }
            // Re-orthogonalize against tangent
            normal = (normal - t * normal.dot(t)).normalize_or(normal);
        }
        let binormal = t.cross(normal).normalize_or(Vec3::Z);
        let frac = arc[i] / total_len;
        let rad = r_start + (r_end - r_start) * frac;
        for s in 0..segs {
            let phi = TAU * s as f32 / segs as f32;
            let dir = normal * phi.cos() + binormal * phi.sin();
            let pos = pts[i] + dir * rad;
            mesh.vertices.push(Vertex::new(pos, dir, Vec2::new(s as f32 / segs as f32, frac)));
        }
    }

    let ring_count = if closed { n } else { n - 1 };
    for i in 0..ring_count {
        let i_next = (i + 1) % n;
        let r_a = (i * segs) as u32;
        let r_b = (i_next * segs) as u32;
        for s in 0..segs {
            let s_next = (s + 1) % segs;
            let a0 = r_a + s as u32;
            let a1 = r_a + s_next as u32;
            let b0 = r_b + s as u32;
            let b1 = r_b + s_next as u32;
            // Outward CCW winding: (a1 - a0) x (b1 - a0) = (+binormal) x (+tangent) = +normal
            mesh.indices.extend_from_slice(&[a0, a1, b1, a0, b1, b0]);
        }
    }

    if !closed && cap_ends {
        // Dedicated flat-normal rim vertices for crisp 90-degree solid end caps (no dark hollow-cap pillowing!)
        let n0 = -tangents[0];
        let c0 = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex::new(pts[0], n0, Vec2::splat(0.5)));
        let cap0_base = mesh.vertices.len() as u32;
        for s in 0..segs {
            let p = mesh.vertices[s].pos();
            mesh.vertices.push(Vertex::new(p, n0, Vec2::splat(0.5)));
        }
        for s in 0..segs as u32 {
            let s_next = (s + 1) % segs as u32;
            mesh.indices
                .extend_from_slice(&[c0, cap0_base + s_next, cap0_base + s]);
        }

        let n1 = tangents[n - 1];
        let c1 = mesh.vertices.len() as u32;
        let last_ring = (n - 1) * segs;
        mesh.vertices.push(Vertex::new(pts[n - 1], n1, Vec2::splat(0.5)));
        let cap1_base = mesh.vertices.len() as u32;
        for s in 0..segs {
            let p = mesh.vertices[last_ring + s].pos();
            mesh.vertices.push(Vertex::new(p, n1, Vec2::splat(0.5)));
        }
        for s in 0..segs as u32 {
            let s_next = (s + 1) % segs as u32;
            mesh.indices
                .extend_from_slice(&[c1, cap1_base + s, cap1_base + s_next]);
        }
    }

    if mesh.signed_volume() < 0.0 {
        for tri in mesh.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
        for v in &mut mesh.vertices {
            v.normal = [-v.normal[0], -v.normal[1], -v.normal[2]];
        }
    }
    mesh.recompute_tangents();
    mesh.bump_generation();
    mesh
}

fn earclip_2d(poly: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let cross2 = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> f32 {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let point_in_tri = |p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> bool {
        cross2(a, b, p) >= -1e-7 && cross2(b, c, p) >= -1e-7 && cross2(c, a, p) >= -1e-7
    };
    let mut idx: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity(n - 2);
    let mut guard = n * n;
    while idx.len() > 3 && guard > 0 {
        guard -= 1;
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let i0 = idx[(k + m - 1) % m];
            let i1 = idx[k];
            let i2 = idx[(k + 1) % m];
            let (a, b, c) = (poly[i0], poly[i1], poly[i2]);
            if cross2(a, b, c) <= 1e-8 {
                continue;
            }
            let mut any_inside = false;
            for (j_pos, &ij) in idx.iter().enumerate() {
                if j_pos == (k + m - 1) % m || j_pos == k || j_pos == (k + 1) % m {
                    continue;
                }
                if point_in_tri(poly[ij], a, b, c) {
                    any_inside = true;
                    break;
                }
            }
            if !any_inside {
                tris.push([i0, i1, i2]);
                idx.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        tris.push([idx[0], idx[1], idx[2]]);
    }
    tris
}

/// Watertight 2D simple polygon extrusion along +Y (from `y = 0` to `y = height`) with
/// ear-clipping triangulation (handles arbitrary concave shapes) and optional top/bottom chamfer bevel.
pub fn build_extrude_2d(raw_pts: &[[f32; 2]], height_in: f32, bevel_in: f32) -> TriMesh {
    let mut poly: Vec<[f32; 2]> = raw_pts
        .iter()
        .copied()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();
    poly.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6);
    if poly.len() > 2 {
        let last = *poly.last().unwrap();
        if (poly[0][0] - last[0]).hypot(poly[0][1] - last[1]) < 1e-6 {
            poly.pop();
        }
    }
    let n = poly.len();
    if n < 3 {
        return TriMesh::new();
    }
    // Ensure positive signed area (CCW in 2D)
    let mut area2 = 0.0f32;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        area2 += a[0] * b[1] - b[0] * a[1];
    }
    if area2.abs() < 1e-9 {
        return TriMesh::new();
    }
    if area2 < 0.0 {
        poly.reverse();
    }
    let h = height_in.max(1e-4);
    let bev = bevel_in.clamp(0.0, h * 0.4);
    let cap_tris = earclip_2d(&poly);
    if cap_tris.is_empty() {
        return TriMesh::new();
    }

    // Optional inward-offset miter ring for top & bottom chamfers
    let inset_poly: Vec<[f32; 2]> = if bev > 1e-5 {
        (0..n)
            .map(|i| {
                let prev = poly[(i + n - 1) % n];
                let curr = poly[i];
                let next = poly[(i + 1) % n];
                let e0 = Vec2::new(curr[0] - prev[0], curr[1] - prev[1]).normalize_or(Vec2::X);
                let e1 = Vec2::new(next[0] - curr[0], next[1] - curr[1]).normalize_or(Vec2::X);
                // Inward left normals for CCW polygon
                let n0 = Vec2::new(-e0.y, e0.x);
                let n1 = Vec2::new(-e1.y, e1.x);
                let bis = (n0 + n1).normalize_or(n0);
                let denom = bis.dot(n0).max(0.35);
                let d = (bev / denom).min(bev * 2.5);
                [curr[0] + bis.x * d, curr[1] + bis.y * d]
            })
            .collect()
    } else {
        poly.clone()
    };

    // Build shared-vertex watertight rings (2 rings without bevel, 4 rings with bevel)
    let rings: Vec<(f32, &[[f32; 2]])> = if bev > 1e-5 {
        vec![(0.0, &inset_poly), (bev, &poly), (h - bev, &poly), (h, &inset_poly)]
    } else {
        vec![(0.0, &poly), (h, &poly)]
    };

    let mut mesh = TriMesh::new();
    for &(y, pts) in &rings {
        for p in pts {
            // Map 2D (x, z_2d) -> 3D (x, y, -z_2d) so CCW 2D maps to +Y outward top cap!
            mesh.vertices.push(Vertex::new(Vec3::new(p[0], y, -p[1]), Vec3::Y, Vec2::new(p[0], p[1])));
        }
    }
    let nr = rings.len();
    for r in 0..(nr - 1) {
        let a_base = (r * n) as u32;
        let b_base = ((r + 1) * n) as u32;
        for i in 0..n {
            let j = (i + 1) % n;
            let a0 = a_base + i as u32;
            let a1 = a_base + j as u32;
            let b0 = b_base + i as u32;
            let b1 = b_base + j as u32;
            mesh.indices.extend_from_slice(&[a0, a1, b1, a0, b1, b0]);
        }
    }
    // Bottom cap (ring 0, outward -Y => CW when viewed from +Y)
    for &[i0, i1, i2] in &cap_tris {
        mesh.indices.extend_from_slice(&[i0 as u32, i2 as u32, i1 as u32]);
    }
    // Top cap (last ring, outward +Y => CCW when viewed from +Y)
    let top_base = ((nr - 1) * n) as u32;
    for &[i0, i1, i2] in &cap_tris {
        mesh.indices.extend_from_slice(&[top_base + i0 as u32, top_base + i1 as u32, top_base + i2 as u32]);
    }

    if mesh.signed_volume() < 0.0 {
        for tri in mesh.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
    }
    crate::boolean::compute_crease_normals(&mut mesh, 38.0);
    mesh.recompute_tangents();
    mesh.bump_generation();
    mesh
}

#[cfg(test)]
mod cad_ext_tests {
    use super::*;

    #[test]
    fn swept_tube_and_concave_extrude2d_are_watertight_manifold() {
        let arm = build_swept_tube(
            &[[0.0, 0.0, 0.0], [0.03, 0.3, 0.0], [0.15, 0.45, 0.0], [0.28, 0.40, 0.05]],
            0.03,
            0.015,
            20,
            4,
            false,
            true,
        );
        let st_arm = arm.topology_stats();
        assert!(st_arm.is_watertight_manifold(), "tube stats={st_arm:?}");
        assert!(arm.signed_volume() > 0.0, "tube vol={}", arm.signed_volume());
        for tri in arm.indices.chunks_exact(3) {
            let p0 = arm.vertices[tri[0] as usize].pos();
            let p1 = arm.vertices[tri[1] as usize].pos();
            let p2 = arm.vertices[tri[2] as usize].pos();
            let fn_dir = (p1 - p0).cross(p2 - p0).normalize_or(Vec3::Y);
            for &vi in tri {
                let vn = Vec3::from_array(arm.vertices[vi as usize].normal);
                assert!(
                    vn.dot(fn_dir) > 0.2,
                    "swept tube vertex normal inverted relative to face normal: vn={vn:?} fn={fn_dir:?}"
                );
            }
        }

        // Concave L-bracket polygon with chamfer bevel
        let l_poly = [[0.0, 0.0], [1.0, 0.0], [1.0, 0.3], [0.3, 0.3], [0.3, 1.0], [0.0, 1.0]];
        let bracket = build_extrude_2d(&l_poly, 0.25, 0.02);
        let st_b = bracket.topology_stats();
        assert!(st_b.is_watertight_manifold(), "extrude2d stats={st_b:?}");
        assert!(bracket.signed_volume() > 0.10, "extrude2d vol={}", bracket.signed_volume());
    }

    #[test]
    fn revolved_cinema_assets_have_zero_degenerate_pole_triangles() {
        for spec in [
            CinemaAssetSpec::FlutedBackdrop { width: 4.0, height: 2.5, depth: 0.24, flutes: 12 },
            CinemaAssetSpec::SculptedVase { height: 0.72, radius: 0.22, segments: 32 },
            CinemaAssetSpec::JadeBowl { radius: 0.34, height: 0.16, segments: 32 },
        ] {
            let m = spec.build();
            let stats = m.topology_stats();
            assert_eq!(
                stats.degenerate_triangles, 0,
                "revolved asset should emit zero degenerate pole triangles: {stats:?}"
            );
        }
    }
}
