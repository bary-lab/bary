//! Robust 3D planar ear-clipping triangulator for arbitrary convex and concave N-gons.
//! Used by both OpenUSD (`.usda`) and Wavefront (`.obj`) importers.

use bary_math::Vec3;

#[derive(Clone, Copy)]
struct Pt2 {
    x: f64,
    y: f64,
}

#[inline]
fn cross2(a: Pt2, b: Pt2, c: Pt2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

#[inline]
fn dist_sq2(a: Pt2, b: Pt2) -> f64 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

/// Returns true if `p` lies inside or on the boundary of CCW triangle `(a, b, c)`,
/// ignoring points coincident with any of the triangle's own vertices.
fn point_in_ccw_triangle(p: Pt2, a: Pt2, b: Pt2, c: Pt2) -> bool {
    if dist_sq2(p, a) < 1e-14 || dist_sq2(p, b) < 1e-14 || dist_sq2(p, c) < 1e-14 {
        return false;
    }
    let c1 = cross2(a, b, p);
    let c2 = cross2(b, c, p);
    let c3 = cross2(c, a, p);
    c1 >= -1e-10 && c2 >= -1e-10 && c3 >= -1e-10
}

/// Triangulate a 3D polygon `face` (indexing into `positions`) via Newell projection + ear-clipping.
/// Handles arbitrary concave and convex N-gons while preserving the original face winding.
pub(crate) fn triangulate_polygon_ear_clip(positions: &[Vec3], face: &[usize]) -> Vec<[usize; 3]> {
    // Strip consecutive duplicates and out-of-bounds indices
    let mut poly: Vec<usize> = Vec::with_capacity(face.len());
    for &idx in face {
        if idx >= positions.len() || !positions[idx].is_finite() {
            continue;
        }
        if poly.last().copied() != Some(idx) {
            poly.push(idx);
        }
    }
    while poly.len() >= 2 && poly.first() == poly.last() {
        poly.pop();
    }

    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[poly[0], poly[1], poly[2]]];
    }

    // 1. Compute Newell normal in f64
    let mut nx = 0.0f64;
    let mut ny = 0.0f64;
    let mut nz = 0.0f64;
    for i in 0..n {
        let c = positions[poly[i]];
        let nxt = positions[poly[(i + 1) % n]];
        let (cx, cy, cz) = (c.x as f64, c.y as f64, c.z as f64);
        let (dx, dy, dz) = (nxt.x as f64, nxt.y as f64, nxt.z as f64);
        nx += (cy - dy) * (cz + dz);
        ny += (cz - dz) * (cx + dx);
        nz += (cx - dx) * (cy + dy);
    }
    let n_len_sq = nx * nx + ny * ny + nz * nz;
    if !n_len_sq.is_finite() || n_len_sq < 1e-18 {
        // Degenerate / zero-area polygon: safe fan fallback
        let mut tris = Vec::with_capacity(n - 2);
        for k in 1..(n - 1) {
            tris.push([poly[0], poly[k], poly[k + 1]]);
        }
        return tris;
    }
    let inv_len = 1.0 / n_len_sq.sqrt();
    let (nx, ny, nz) = (nx * inv_len, ny * inv_len, nz * inv_len);

    // 2. Orthonormal 2D projection basis (u, v) right-handed with normal n
    let (ux, uy, uz) = if ny.abs() < 0.99 {
        // cross((0,1,0), n) = (nz, 0, -nx)
        let l = (nz * nz + nx * nx).sqrt().max(1e-12);
        (nz / l, 0.0, -nx / l)
    } else {
        // cross((1,0,0), n) = (0, -nz, ny)
        let l = (nz * nz + ny * ny).sqrt().max(1e-12);
        (0.0, -nz / l, ny / l)
    };
    // v = cross(n, u)
    let vx = ny * uz - nz * uy;
    let vy = nz * ux - nx * uz;
    let vz = nx * uy - ny * ux;

    let mut pts: Vec<Pt2> = poly
        .iter()
        .map(|&idx| {
            let p = positions[idx];
            let (px, py, pz) = (p.x as f64, p.y as f64, p.z as f64);
            Pt2 {
                x: px * ux + py * uy + pz * uz,
                y: px * vx + py * vy + pz * vz,
            }
        })
        .collect();

    // Verify 2D CCW signed area; if negative due to numeric degeneracy, flip Y
    let mut area2 = 0.0f64;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        area2 += a.x * b.y - b.x * a.y;
    }
    if area2 < 0.0 {
        for pt in &mut pts {
            pt.y = -pt.y;
        }
    }

    // 3. Ear clipping
    let mut rem: Vec<usize> = (0..n).collect();
    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(n - 2);
    let max_steps = n * n + 16;
    let mut steps = 0usize;

    while rem.len() > 3 && steps < max_steps {
        steps += 1;
        let m = rem.len();
        let mut best_ear: Option<(usize, f64)> = None;
        let find_best = m <= 64;

        // Pass 1: strict convex ears with no contained polygon vertices
        for i in 0..m {
            let prev_i = rem[(i + m - 1) % m];
            let curr_i = rem[i];
            let next_i = rem[(i + 1) % m];
            let a = pts[prev_i];
            let b = pts[curr_i];
            let c = pts[next_i];

            let area = cross2(a, b, c);
            if area <= 1e-10 {
                continue;
            }
            let mut contains_other = false;
            for &other in &rem {
                if other == prev_i || other == curr_i || other == next_i {
                    continue;
                }
                if point_in_ccw_triangle(pts[other], a, b, c) {
                    contains_other = true;
                    break;
                }
            }
            if !contains_other {
                let perim_sq = dist_sq2(a, b) + dist_sq2(b, c) + dist_sq2(c, a);
                let quality = area / perim_sq.max(1e-12);
                if !find_best {
                    best_ear = Some((i, quality));
                    break;
                }
                if best_ear.is_none_or(|(_, q)| quality > q) {
                    best_ear = Some((i, quality));
                }
            }
        }

        // Pass 2: relaxed ear tolerance for collinear / near-degenerate corners
        if best_ear.is_none() {
            let mut fallback_idx = 0usize;
            let mut fallback_area = f64::NEG_INFINITY;
            for i in 0..m {
                let a = pts[rem[(i + m - 1) % m]];
                let b = pts[rem[i]];
                let c = pts[rem[(i + 1) % m]];
                let area = cross2(a, b, c);
                if area > fallback_area {
                    fallback_area = area;
                    fallback_idx = i;
                }
            }
            best_ear = Some((fallback_idx, fallback_area));
        }

        let (ear_pos, _) = best_ear.unwrap();
        let prev_i = rem[(ear_pos + m - 1) % m];
        let curr_i = rem[ear_pos];
        let next_i = rem[(ear_pos + 1) % m];
        let tri = [poly[prev_i], poly[curr_i], poly[next_i]];
        if tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0] {
            tris.push(tri);
        }
        rem.remove(ear_pos);
    }

    if rem.len() == 3 {
        let tri = [poly[rem[0]], poly[rem[1]], poly[rem[2]]];
        if tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0] {
            tris.push(tri);
        }
    }

    tris
}
