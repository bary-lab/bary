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
}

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

impl CinemaAssetSpec {
    pub fn build(&self) -> TriMesh {
        match *self {
            Self::BeveledBox { size, bevel, segments } => build_beveled_box(size, bevel, segments),
            Self::StudioCyclorama { width, depth, height, curve_radius } => {
                build_studio_cyclorama(width, depth, height, curve_radius)
            }
            Self::FlutedBackdrop { width, height, depth, flutes } => {
                build_fluted_backdrop(width, height, depth, flutes)
            }
            Self::SculptedVase { height, radius, segments } => {
                build_sculpted_vase(height, radius, segments)
            }
            Self::JadeBowl { radius, height, segments } => build_jade_bowl(radius, height, segments),
            Self::DrapedCurtain { width, height, folds } => build_draped_curtain(width, height, folds),
            Self::PerfumeFlaconGlass { scale } => {
                build_perfume_flacon_glass().transformed(Mat4::from_scale(Vec3::splat(scale)))
            }
            Self::PerfumeFlaconLiquid { scale } => {
                build_perfume_flacon_liquid().transformed(Mat4::from_scale(Vec3::splat(scale)))
            }
            Self::PerfumeFlaconCollar { scale } => {
                build_perfume_flacon_collar().transformed(Mat4::from_scale(Vec3::splat(scale)))
            }
            Self::PerfumeFlaconCap { scale } => {
                build_perfume_flacon_cap().transformed(Mat4::from_scale(Vec3::splat(scale)))
            }
            Self::ArchWindowWall { width, height, thickness } => {
                build_arch_window_wall(width, height, thickness).0
            }
            Self::ArchWindowMullions { width, height, thickness } => {
                build_arch_window_wall(width, height, thickness).1
            }
            Self::CyberFacade { width, height, depth, variant } => {
                build_cyber_facade(width, height, depth, variant)
            }
        }
    }
}

/// Smoothly rounded / chamfered super-box that catches authentic micro-specular edge highlights!
/// Centered at the origin with exact extents `[-size/2, +size/2]`.
pub fn build_beveled_box(size: [f32; 3], bevel_in: f32, segs_in: u32) -> TriMesh {
    let hx = size[0].abs().max(0.005) * 0.5;
    let hy = size[1].abs().max(0.005) * 0.5;
    let hz = size[2].abs().max(0.005) * 0.5;
    let r = bevel_in.clamp(0.001, hx.min(hy).min(hz) * 0.48);
    let ix = (hx - r).max(0.0);
    let iy = (hy - r).max(0.0);
    let iz = (hz - r).max(0.0);

    // Build an subdivided cube and project each vertex onto the rounded-box SDF surface!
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

    let map_axis = |t: f32, inner: f32, rad: f32| -> f32 {
        // Non-uniform spacing clusters vertices tightly along the rounded bevels!
        let s = t * 2.0 - 1.0; // -1..1
        let a = s.abs();
        let sign = s.signum();
        let edge_frac = 0.28;
        if a <= 1.0 - edge_frac {
            sign * (a / (1.0 - edge_frac)) * inner
        } else {
            let u = (a - (1.0 - edge_frac)) / edge_frac; // 0..1 across bevel arc
            sign * (inner + rad * (u * PI * 0.5).sin())
        }
    };

    for (normal, right, up) in faces {
        let base = mesh.vertices.len() as u32;
        for j in 0..=n {
            let v = j as f32 / n as f32;
            for i in 0..=n {
                let u = i as f32 / n as f32;
                let lx = map_axis(u, 1.0, 0.35);
                let ly = map_axis(v, 1.0, 0.35);
                let raw = normal * 1.35 + right * lx + up * ly;
                // Map raw cube point smoothly onto exact rounded box (inner core + sphere radius r)
                let scale_raw = Vec3::new(
                    raw.x * (hx / 1.35),
                    raw.y * (hy / 1.35),
                    raw.z * (hz / 1.35),
                );
                let clamped = Vec3::new(
                    scale_raw.x.clamp(-ix, ix),
                    scale_raw.y.clamp(-iy, iy),
                    scale_raw.z.clamp(-iz, iz),
                );
                let mut diff = scale_raw - clamped;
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
        // Skip zero-length crease bridge rings
        let d = (profile[i + 1].0 - profile[i].0).hypot(profile[i + 1].1 - profile[i].1);
        if d < 1e-5 {
            continue;
        }
        for s in 0..segs {
            let a = (i as u32) * stride + s;
            let b = a + 1;
            let c = a + stride + 1;
            let d_idx = a + stride;
            // Winding for outward-facing +Y ascending profile
            mesh.indices.extend_from_slice(&[a, d_idx, c, a, c, b]);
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
