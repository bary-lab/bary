//! Geometry, parametric primitives, SAH BVH, Half-Edge topology modeling,
//! solid CSG Booleans, high-poly parallel Sculpting, and Procedural Geometry Nodes.

pub mod assets;
pub mod boolean;
pub mod bvh;
pub mod half_edge;
pub mod mesh;
pub mod nodes;
pub mod physics;
pub mod primitives;
pub mod sculpt;

pub use assets::{
    CinemaAssetSpec, build_arch_window_wall, build_beveled_box, build_cyber_facade,
    build_draped_curtain, build_fluted_backdrop, build_jade_bowl, build_perfume_flacon_cap,
    build_perfume_flacon_collar, build_perfume_flacon_glass, build_perfume_flacon_liquid,
    build_sculpted_vase, build_studio_cyclorama, revolve_profile,
};
pub use boolean::{BooleanOp, csg_boolean};
pub use bvh::{BvhHit, BvhNode, MeshBvh};
pub use half_edge::{
    HalfEdgeBuildDiagnostics, HalfEdgeBuildError, HalfEdgeMesh, HalfEdgeTopologySummary,
};
pub use mesh::{MeshCleanReport, MeshTopologyStats, TopologyReport, TriMesh, Vertex};
pub use nodes::{GeoLink, GeoNode, GeoNodeError, GeoNodeGraph, GeoNodeKind};
pub use physics::{
    BodyMotion, ClothConstraint, ClothState, ColliderShape, RigidBodyState, SolverBody,
    step_rigid_bodies,
};
pub use primitives::PrimitiveSpec;
pub use sculpt::{BrushFalloff, SculptBrushKind, SculptResult, SculptStroke, apply_sculpt_stroke};

#[cfg(test)]
mod tests {
    use super::*;
    use bary_math::{Mat4, Ray, Vec3};

    #[test]
    fn all_primitives_produce_valid_geometry_and_bvh() {
        let specs = [
            PrimitiveSpec::Cube { size: [1.0, 2.0, 3.0] },
            PrimitiveSpec::UvSphere { radius: 1.0, segments: 24, rings: 12 },
            PrimitiveSpec::IcoSphere { radius: 1.0, subdivisions: 2 },
            PrimitiveSpec::Cylinder { radius: 0.5, height: 2.0, segments: 24 },
            PrimitiveSpec::Cone { radius: 0.5, height: 1.5, segments: 24 },
            PrimitiveSpec::Torus {
                major_radius: 1.0,
                minor_radius: 0.3,
                major_segments: 24,
                minor_segments: 12,
            },
            PrimitiveSpec::Plane {
                width: 4.0,
                depth: 4.0,
                subdivisions_x: 4,
                subdivisions_z: 4,
            },
            PrimitiveSpec::Capsule {
                radius: 0.4,
                height: 1.6,
                segments: 24,
                rings: 6,
            },
        ];

        for spec in specs {
            let mesh = spec.build();
            assert!(mesh.vertex_count() > 0);
            assert!(mesh.triangle_count() > 0);
            let aabb = mesh.compute_aabb();
            assert!(aabb.is_valid());
            let bvh = MeshBvh::build(&mesh);
            assert!(!bvh.is_empty());
            let stats = mesh.topology_stats();
            assert_eq!(stats.non_manifold_edges, 0, "non-manifold on {:?}", spec);
        }
    }

    #[test]
    fn cube_is_watertight_and_bvh_raycast_exact() {
        let mesh = PrimitiveSpec::Cube { size: [2.0, 2.0, 2.0] }.build();
        let stats = mesh.topology_stats();
        assert!(stats.is_watertight_manifold());

        let bvh = MeshBvh::build(&mesh);
        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z);
        let hit = bvh.intersect_ray(&mesh, &ray, 0.0, 100.0).expect("must hit front face");
        assert!((hit.t - 4.0).abs() < 1e-4);
        assert!((hit.point - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-4);
        assert!((hit.normal - Vec3::Z).length() < 1e-4);
    }

    #[test]
    fn half_edge_modeling_preserves_euler_characteristic_and_manifold() {
        let cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        let he = HalfEdgeMesh::from_trimesh(&cube, true);
        let topo = he.validate_topology().expect("cube topology valid");
        assert_eq!(topo.vertices, 8);
        assert_eq!(topo.faces, 6);
        assert_eq!(topo.edges, 12);
        assert_eq!(topo.euler_characteristic, 2);
        assert_eq!(topo.boundary_half_edges, 0);

        // Select top face, inset, then extrude upward
        let top_faces = he.select_faces_by_normal(Vec3::Y, 0.9);
        assert_eq!(top_faces.len(), 1);
        let inset = he.inset_faces(&top_faces, 0.25, 0.0);
        let inset_topo = inset.validate_topology().expect("inset topology valid");
        assert_eq!(inset_topo.euler_characteristic, 2);
        assert_eq!(inset_topo.boundary_half_edges, 0);

        let top_after = inset.select_faces_by_normal(Vec3::Y, 0.9);
        // Extrude inner face (smallest area top face)
        let inner = top_after[0];
        let extruded = inset.extrude_faces(&[inner], 0.6, None);
        let ext_topo = extruded.validate_topology().expect("extruded topology valid");
        assert_eq!(ext_topo.euler_characteristic, 2);
        assert_eq!(ext_topo.boundary_half_edges, 0);

        // Bevel and Catmull-Clark subdivision
        let beveled = he.bevel(0.15, 1);
        let bev_topo = beveled.validate_topology().expect("beveled topology valid");
        assert_eq!(bev_topo.euler_characteristic, 2);
        assert_eq!(bev_topo.boundary_half_edges, 0);

        let subdiv = he.catmull_clark_subdivide(2);
        let sub_topo = subdiv.validate_topology().expect("subdiv topology valid");
        assert_eq!(sub_topo.faces, 6 * 4 * 4);
        assert_eq!(sub_topo.euler_characteristic, 2);
        assert_eq!(sub_topo.boundary_half_edges, 0);
    }

    #[test]
    fn csg_boolean_union_difference_intersection() {
        let cube = PrimitiveSpec::Cube { size: [1.4, 1.4, 1.4] }.build();
        let sphere = PrimitiveSpec::IcoSphere { radius: 0.95, subdivisions: 2 }
            .build()
            .transformed(Mat4::from_translation(Vec3::new(0.35, 0.25, 0.0)));

        let diff = csg_boolean(&cube, &sphere, BooleanOp::Difference);
        assert!(diff.triangle_count() > cube.triangle_count());
        assert!(diff.compute_aabb().is_valid());

        let union = csg_boolean(&cube, &sphere, BooleanOp::Union);
        assert!(union.triangle_count() > 20);
        let inter = csg_boolean(&cube, &sphere, BooleanOp::Intersection);
        assert!(inter.triangle_count() > 20);
    }

    #[test]
    fn high_poly_sculpt_performance_and_symmetry() {
        // 81,920 triangles / 40,962 vertices icosphere (subdiv 6)
        let mut mesh = PrimitiveSpec::IcoSphere { radius: 1.0, subdivisions: 6 }.build();
        assert_eq!(mesh.triangle_count(), 81_920);
        let stroke = SculptStroke {
            brush: SculptBrushKind::Draw,
            points: vec![[0.98, 0.05, 0.0], [0.98, -0.05, 0.0]],
            radius: 0.35,
            strength: 0.14,
            falloff: BrushFalloff::Smooth,
            symmetry_x: true,
            symmetry_y: false,
            symmetry_z: false,
        };
        let res = apply_sculpt_stroke(&mut mesh, &stroke);
        assert!(res.affected_vertices > 200);
        println!(
            "High-poly 81,920-tri sculpt stroke: {} verts displaced in {:.2} ms",
            res.affected_vertices, res.stroke_ms
        );
        // Bounding box should have expanded symmetrically on both +X and -X
        let aabb = mesh.compute_aabb();
        assert!(aabb.max.x > 1.05 && aabb.min.x < -1.05, "aabb={aabb:?}");
    }

    #[test]
    fn procedural_geometry_node_presets_and_cycle_detection() {
        for graph in [
            GeoNodeGraph::preset_procedural_terrain(),
            GeoNodeGraph::preset_radial_temple(),
            GeoNodeGraph::preset_scattered_crystals(),
        ] {
            let mesh = graph.evaluate().expect("preset must evaluate");
            assert!(mesh.triangle_count() > 100, "empty mesh for {}", graph.name);
            assert!(mesh.compute_aabb().is_valid());
        }

        // Cycle detection check
        let mut cyclic = GeoNodeGraph::preset_procedural_terrain();
        cyclic.links.push(GeoLink {
            from_node: 2,
            to_node: 1,
            to_port: "geometry".into(),
        });
        // Add transform cycle 10 <-> 11 -> output
        cyclic.nodes.insert(
            10,
            GeoNode {
                id: 10,
                name: "A".into(),
                kind: GeoNodeKind::Smooth { iterations: 1, factor: 0.3 },
                ui_pos: [0.0, 0.0],
            },
        );
        cyclic.nodes.insert(
            11,
            GeoNode {
                id: 11,
                name: "B".into(),
                kind: GeoNodeKind::Smooth { iterations: 1, factor: 0.3 },
                ui_pos: [0.0, 0.0],
            },
        );
        cyclic.links = vec![
            GeoLink { from_node: 11, to_node: 10, to_port: "geometry".into() },
            GeoLink { from_node: 10, to_node: 11, to_port: "geometry".into() },
            GeoLink { from_node: 10, to_node: 3, to_port: "geometry".into() },
        ];
        assert!(matches!(cyclic.evaluate(), Err(GeoNodeError::CycleDetected(_))));
    }

    #[test]
    fn rigid_body_and_xpbd_cloth_simulation_behave_physically() {
        // 1. Falling rigid sphere bounces cleanly on y=0 ground and never penetrates floor
        let mut bodies = vec![
            SolverBody {
                id: 1,
                pos: Vec3::new(0.0, 3.0, 0.0),
                vel: Vec3::ZERO,
                inv_mass: 1.0,
                restitution: 0.6,
                friction: 0.4,
                collider: ColliderShape::Sphere { radius: 0.5 },
            },
            SolverBody {
                id: 2,
                pos: Vec3::new(0.1, 5.0, 0.0),
                vel: Vec3::ZERO,
                inv_mass: 1.0,
                restitution: 0.5,
                friction: 0.4,
                collider: ColliderShape::Sphere { radius: 0.5 },
            },
        ];
        for _ in 0..120 {
            step_rigid_bodies(&mut bodies, Vec3::new(0.0, -9.81, 0.0), 0.0, 1.0 / 60.0);
        }
        assert!(bodies[0].pos.y >= 0.49 && bodies[0].pos.y < 1.8, "y={}", bodies[0].pos.y);
        assert!(bodies[1].pos.y >= 0.49);

        // 2. XPBD cloth drapes over a sphere obstacle cleanly without penetrating it
        let mut cloth_mesh = PrimitiveSpec::Plane {
            width: 2.0,
            depth: 2.0,
            subdivisions_x: 12,
            subdivisions_z: 12,
        }
        .build()
        .transformed(Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0)));
        let mut cloth = ClothState::from_mesh(&cloth_mesh, &[], 0.92);
        let sphere_obs = [(Vec3::new(0.0, 1.0, 0.0), 0.6)];
        for _ in 0..60 {
            cloth.step(&mut cloth_mesh, Vec3::new(0.0, -9.81, 0.0), 0.0, &sphere_obs, 1.0 / 60.0);
        }
        let aabb = cloth_mesh.compute_aabb();
        // Cloth dropped from y=2.0 and draped smoothly around sphere top (~1.63) & sides (<1.4)
        assert!(aabb.max.y > 1.55 && aabb.min.y < 1.45, "cloth aabb={aabb:?}");
    }

    #[test]
    fn csg_boolean_coplanar_overlapping_cubes_union_difference_intersection() {
        // Two unit cubes sharing exact y=±0.5 and z=±0.5 planes, overlapping in x ∈ [0.0, 0.5]
        let cube_a = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        let cube_b = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }
            .build()
            .transformed(Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)));

        let union = csg_boolean(&cube_a, &cube_b, BooleanOp::Union);
        let u_diag = union.topology_diagnostics();
        assert_eq!(u_diag.non_finite_vertices, 0);
        assert_eq!(u_diag.degenerate_triangles, 0);
        assert!(union.triangle_count() >= 12);
        let u_aabb = union.compute_aabb();
        assert!((u_aabb.min.x - (-0.5)).abs() < 1e-3 && (u_aabb.max.x - 1.0).abs() < 1e-3);
        assert!((union.signed_volume() - 1.5).abs() < 0.05, "union vol={}", union.signed_volume());

        let diff = csg_boolean(&cube_a, &cube_b, BooleanOp::Difference);
        let d_diag = diff.topology_diagnostics();
        assert_eq!(d_diag.non_finite_vertices, 0);
        assert_eq!(d_diag.degenerate_triangles, 0);
        let d_aabb = diff.compute_aabb();
        assert!((d_aabb.min.x - (-0.5)).abs() < 1e-3 && d_aabb.max.x.abs() < 1e-3);
        assert!((diff.signed_volume() - 0.5).abs() < 0.05, "diff vol={}", diff.signed_volume());

        let inter = csg_boolean(&cube_a, &cube_b, BooleanOp::Intersection);
        let i_diag = inter.topology_diagnostics();
        assert_eq!(i_diag.non_finite_vertices, 0);
        assert_eq!(i_diag.degenerate_triangles, 0);
        let i_aabb = inter.compute_aabb();
        assert!(i_aabb.min.x.abs() < 1e-3 && (i_aabb.max.x - 0.5).abs() < 1e-3);
        assert!((inter.signed_volume() - 0.5).abs() < 0.05, "inter vol={}", inter.signed_volume());
    }

    #[test]
    fn csg_boolean_touching_grazing_face_and_identical_meshes() {
        let cube_a = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        // Shares exact x = +0.5 face with opposite normals (grazing contact, zero overlap volume)
        let cube_touch = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }
            .build()
            .transformed(Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)));

        let touch_union = csg_boolean(&cube_a, &cube_touch, BooleanOp::Union);
        assert!((touch_union.signed_volume() - 2.0).abs() < 0.05);
        assert_eq!(touch_union.topology_diagnostics().non_finite_vertices, 0);

        let touch_diff = csg_boolean(&cube_a, &cube_touch, BooleanOp::Difference);
        assert!((touch_diff.signed_volume() - 1.0).abs() < 0.05);

        let touch_inter = csg_boolean(&cube_a, &cube_touch, BooleanOp::Intersection);
        assert_eq!(touch_inter.triangle_count(), 0, "grazing face intersection has zero volume");

        // Identical overlapping meshes A == B
        let id_union = csg_boolean(&cube_a, &cube_a, BooleanOp::Union);
        assert!((id_union.signed_volume() - 1.0).abs() < 0.05);

        let id_inter = csg_boolean(&cube_a, &cube_a, BooleanOp::Intersection);
        assert!((id_inter.signed_volume() - 1.0).abs() < 0.05);

        let id_diff = csg_boolean(&cube_a, &cube_a, BooleanOp::Difference);
        assert_eq!(id_diff.triangle_count(), 0, "A - A must be empty");
    }

    #[test]
    fn csg_boolean_disjoint_empty_and_nan_inputs_never_panic() {
        let cube_a = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        let cube_far = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }
            .build()
            .transformed(Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)));
        let empty = TriMesh::new();

        // Disjoint
        assert_eq!(csg_boolean(&cube_a, &cube_far, BooleanOp::Intersection).triangle_count(), 0);
        assert!((csg_boolean(&cube_a, &cube_far, BooleanOp::Union).signed_volume() - 2.0).abs() < 0.05);
        assert!((csg_boolean(&cube_a, &cube_far, BooleanOp::Difference).signed_volume() - 1.0).abs() < 0.05);

        // Empty left / right / both
        assert_eq!(csg_boolean(&empty, &empty, BooleanOp::Union).triangle_count(), 0);
        assert_eq!(csg_boolean(&empty, &cube_a, BooleanOp::Difference).triangle_count(), 0);
        assert_eq!(csg_boolean(&empty, &cube_a, BooleanOp::Intersection).triangle_count(), 0);
        assert_eq!(csg_boolean(&cube_a, &empty, BooleanOp::Intersection).triangle_count(), 0);
        assert_eq!(csg_boolean(&empty, &cube_a, BooleanOp::Union).triangle_count(), cube_a.triangle_count());
        assert_eq!(csg_boolean(&cube_a, &empty, BooleanOp::Difference).triangle_count(), cube_a.triangle_count());

        // Poisoned NaN triangle mixed into operand
        let mut poisoned = cube_a.clone();
        let base = poisoned.vertices.len() as u32;
        poisoned.vertices.push(Vertex::new(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::Y, bary_math::Vec2::ZERO));
        poisoned.vertices.push(Vertex::new(Vec3::new(1.0, f32::INFINITY, 0.0), Vec3::Y, bary_math::Vec2::ZERO));
        poisoned.vertices.push(Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, bary_math::Vec2::ZERO));
        poisoned.indices.extend_from_slice(&[base, base + 1, base + 2, 9999, 0, 1]);

        let res = csg_boolean(&poisoned, &cube_far, BooleanOp::Union);
        assert_eq!(res.topology_diagnostics().non_finite_vertices, 0);
        assert_eq!(res.topology_diagnostics().out_of_bounds_indices, 0);
    }

    #[test]
    fn mesh_cleanup_weld_degenerate_outward_normals_and_diagnostics() {
        use bary_math::Vec2;

        // Start with an inside-out cube plus duplicate seam vertices, slivers, OOB index, and NaN vertex
        let mut cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        cube.flip_normals(); // Now has negative signed volume (~ -1.0)
        assert!(cube.signed_volume() < -0.9);

        let extra_base = cube.vertices.len() as u32;
        cube.vertices.push(Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::ZERO, Vec2::ZERO));
        cube.vertices.push(Vertex::new(Vec3::new(0.5, 0.0, 0.0), Vec3::ZERO, Vec2::ZERO));
        cube.vertices.push(Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO, Vec2::ZERO)); // collinear
        cube.vertices.push(Vertex::new(Vec3::new(f32::NAN, 1.0, 0.0), Vec3::ZERO, Vec2::ZERO));
        // Collinear sliver, duplicate index tri, NaN tri, OOB tri
        cube.indices.extend_from_slice(&[
            extra_base, extra_base + 1, extra_base + 2,
            0, 0, 1,
            extra_base + 3, 0, 1,
            99999, 0, 1,
        ]);

        let diag_before = cube.topology_diagnostics();
        assert_eq!(diag_before.non_finite_vertices, 1);
        assert_eq!(diag_before.out_of_bounds_indices, 1);
        assert_eq!(diag_before.degenerate_triangles, 4);

        let report = cube.clean_mesh(1e-4, 1e-8);
        assert!(report.welded_vertices >= 16, "cube 24 split verts weld to 8: {report:?}");
        assert_eq!(report.removed_degenerate_triangles, 4);
        assert!(report.flipped_inward_winding, "inside-out cube must be flipped outward");
        assert_eq!(report.remaining_vertices, 8);
        assert_eq!(report.remaining_triangles, 12);
        assert!(cube.signed_volume() > 0.99);

        let diag_after = cube.topology_diagnostics();
        assert!(diag_after.is_watertight_manifold(), "cleaned cube must be watertight: {diag_after:?}");
        for v in &cube.vertices {
            assert!(v.pos().is_finite());
            let n = v.norm();
            assert!(n.is_finite() && (n.length() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn mesh_weld_handles_grid_boundary_straddling_vertices() {
        use bary_math::Vec2;
        // Two vertices straddling x = 0.001 cell boundary but only 2e-5 apart (eps = 1e-3)
        let mut mesh = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.00099, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.00101, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
            ],
            vec![0, 2, 3, 1, 2, 3],
        );
        let welded = mesh.weld_vertices(1e-3);
        assert_eq!(welded, 1);
        assert_eq!(mesh.vertex_count(), 3);
    }

    #[test]
    fn half_edge_non_manifold_and_degenerate_defense_never_corrupts_twins() {
        use bary_math::Vec2;

        // 3 triangles sharing the same edge (0,1) + 1 duplicate directed triangle + 1 degenerate + 1 OOB + 1 NaN vert
        let bad = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, 1.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, -1.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
            ],
            vec![
                0, 1, 2, // face 0 uses directed (0->1)
                1, 0, 3, // face 1 uses opposite (1->0): valid twin with face 0!
                0, 1, 4, // face 2 duplicates (0->1) AND pushes edge {0,1} to 3 faces -> non-manifold!
                0, 1, 2, // exact duplicate face -> non-manifold!
                0, 0, 1, // degenerate
                5, 0, 1, // references NaN vertex
                99, 0, 1, // OOB index
            ],
        );

        let (he, diag) = HalfEdgeMesh::from_mesh(&bad);
        assert_eq!(diag.non_finite_vertices_detected, 1);
        assert_eq!(diag.skipped_out_of_bounds_faces, 1);
        assert!(diag.skipped_degenerate_faces >= 2);
        assert_eq!(diag.skipped_non_manifold_faces, 2);
        assert!(diag.non_manifold_edges_detected >= 1);
        // Resulting HalfEdgeMesh MUST have valid symmetric twins & pass strict topology validation!
        let summary = he.validate_topology().expect("twins and loops must remain valid");
        assert_eq!(summary.faces, 2);

        // Strict constructor returns deterministic NonManifold error
        assert!(matches!(
            HalfEdgeMesh::try_from_mesh(&bad),
            Err(HalfEdgeBuildError::NonManifold { .. })
        ));
    }

    #[test]
    fn sah_bvh_handles_2000_coincident_centroids_and_nan_triangles_without_stack_overflow() {
        use bary_math::Vec2;

        // 2,000 distinct rotated triangles ALL sharing the exact same centroid (0, 0, 0)!
        let mut verts = Vec::with_capacity(6000 + 3);
        let mut indices = Vec::with_capacity(6000 + 6);
        for i in 0..2000u32 {
            let angle = (i as f32) * 0.00314159;
            let (s, c) = angle.sin_cos();
            let base = verts.len() as u32;
            let p0 = Vec3::new(c, s, 0.0);
            let p1 = Vec3::new(-0.5 * c - 0.866 * s, -0.5 * s + 0.866 * c, 0.0);
            let p2 = -(p0 + p1); // guarantees exact centroid == (0, 0, 0)
            verts.push(Vertex::new(p0, Vec3::Z, Vec2::ZERO));
            verts.push(Vertex::new(p1, Vec3::Z, Vec2::ZERO));
            verts.push(Vertex::new(p2, Vec3::Z, Vec2::ZERO));
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
        // Append NaN and OOB triangles
        let nan_base = verts.len() as u32;
        verts.push(Vertex::new(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::Z, Vec2::ZERO));
        verts.push(Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Z, Vec2::ZERO));
        verts.push(Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Z, Vec2::ZERO));
        indices.extend_from_slice(&[nan_base, nan_base + 1, nan_base + 2, 999_999, 0, 1]);

        let mesh = TriMesh::from_parts(verts, indices);
        let bvh = MeshBvh::build(&mesh);
        assert!(!bvh.is_empty());
        assert_eq!(bvh.tri_indices.len(), 2000);
        // Zero-extent centroid box collapses directly into a single leaf (zero recursion overflow!)
        assert_eq!(bvh.nodes.len(), 1);
        assert!(bvh.root_aabb().is_valid());

        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z);
        let hit = bvh.intersect_ray(&mesh, &ray, 0.0, 100.0).expect("must hit coincident triangles");
        assert!((hit.t - 5.0).abs() < 1e-4);

        // NaN ray returns None without panicking
        let nan_ray = Ray { origin: Vec3::splat(f32::NAN), direction: Vec3::NEG_Z };
        assert!(bvh.intersect_ray(&mesh, &nan_ray, 0.0, 100.0).is_none());
    }

    #[test]
    fn physics_rigid_and_xpbd_cloth_resist_bad_dt_zero_mass_coincident_and_nan() {
        use bary_math::Vec2;

        // 1. Rigid bodies: dt <= 0, NaN dt, huge dt, zero mass, NaN initial vel/pos
        let mut bodies = vec![
            SolverBody {
                id: 1,
                pos: Vec3::new(0.0, 2.0, 0.0),
                vel: Vec3::new(f32::NAN, f32::INFINITY, 0.0),
                inv_mass: 1.0,
                restitution: 0.5,
                friction: 0.4,
                collider: ColliderShape::Sphere { radius: 0.5 },
            },
            SolverBody {
                id: 2,
                pos: Vec3::new(0.0, 2.0, 0.0), // coincident!
                vel: Vec3::ZERO,
                inv_mass: 0.0, // static zero inv-mass
                restitution: f32::NAN,
                friction: f32::INFINITY,
                collider: ColliderShape::Sphere { radius: 0.5 },
            },
        ];

        // Non-positive / NaN dt must be no-op
        let pos_before = bodies[0].pos;
        step_rigid_bodies(&mut bodies, Vec3::new(0.0, -9.81, 0.0), 0.0, 0.0);
        step_rigid_bodies(&mut bodies, Vec3::new(0.0, -9.81, 0.0), 0.0, -1.0);
        step_rigid_bodies(&mut bodies, Vec3::new(0.0, -9.81, 0.0), 0.0, f32::NAN);
        assert_eq!(bodies[0].pos, pos_before);

        // Huge dt clamped cleanly + NaN vel sanitized
        step_rigid_bodies(&mut bodies, Vec3::new(0.0, -9.81, 0.0), 0.0, 999.0);
        for b in &bodies {
            assert!(b.pos.is_finite(), "pos={:?}", b.pos);
            assert!(b.vel.is_finite(), "vel={:?}", b.vel);
        }
        assert_eq!(bodies[1].pos, Vec3::new(0.0, 2.0, 0.0), "static body must not move");

        // 2. XPBD cloth: coincident vertices, zero inv_mass, zero/negative/huge/NaN dt, NaN obstacle
        let mut cloth_mesh = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, Vec2::ZERO), // coincident!
                Vertex::new(Vec3::new(1.0, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
            ],
            vec![0, 1, 2],
        );
        let mut cloth = ClothState::from_mesh(&cloth_mesh, &[0], 0.9);
        // Manually inject degenerate zero-len constraint & NaN position
        cloth.constraints.push(ClothConstraint { a: 0, b: 1, rest_len: 0.0, compliance: 0.0 });
        cloth.positions[2] = [f32::NAN, 1.0, 0.0];

        cloth.step(&mut cloth_mesh, Vec3::new(0.0, -9.81, 0.0), 0.0, &[], 0.0);
        cloth.step(&mut cloth_mesh, Vec3::new(0.0, -9.81, 0.0), 0.0, &[], -0.5);
        cloth.step(&mut cloth_mesh, Vec3::new(0.0, -9.81, 0.0), 0.0, &[], f32::NAN);
        cloth.step(
            &mut cloth_mesh,
            Vec3::new(0.0, -9.81, 0.0),
            0.0,
            &[(Vec3::splat(f32::NAN), 1.0), (Vec3::ZERO, -5.0)],
            100.0,
        );
        for v in &cloth_mesh.vertices {
            assert!(v.pos().is_finite(), "cloth vertex poisoned: {:?}", v.position);
            assert!(v.norm().is_finite(), "cloth normal poisoned: {:?}", v.normal);
        }
    }

    #[test]
    fn sculpt_brush_guards_invalid_radius_empty_mesh_and_non_finite_points() {
        let mut empty = TriMesh::new();
        let stroke_ok = SculptStroke {
            brush: SculptBrushKind::Draw,
            points: vec![[0.0, 0.0, 0.0]],
            radius: 0.5,
            strength: 0.1,
            falloff: BrushFalloff::Smooth,
            symmetry_x: false,
            symmetry_y: false,
            symmetry_z: false,
        };
        assert_eq!(apply_sculpt_stroke(&mut empty, &stroke_ok).affected_vertices, 0);

        let mut cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        let orig_positions: Vec<[f32; 3]> = cube.vertices.iter().map(|v| v.position).collect();

        for bad_radius in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let mut s = stroke_ok.clone();
            s.radius = bad_radius;
            assert_eq!(apply_sculpt_stroke(&mut cube, &s).affected_vertices, 0);
        }
        let mut nan_pts = stroke_ok.clone();
        nan_pts.points = vec![[f32::NAN, 0.0, 0.0], [0.0, f32::INFINITY, 0.0]];
        assert_eq!(apply_sculpt_stroke(&mut cube, &nan_pts).affected_vertices, 0);

        let mut nan_str = stroke_ok;
        nan_str.strength = f32::NAN;
        assert_eq!(apply_sculpt_stroke(&mut cube, &nan_str).affected_vertices, 0);

        let after_positions: Vec<[f32; 3]> = cube.vertices.iter().map(|v| v.position).collect();
        assert_eq!(orig_positions, after_positions);
    }

    #[test]
    fn csg_boolean_coplanar_shared_x0_and_z05_planes() {
        // Cube A: x ∈ [0, 1], y ∈ [-0.5, 0.5], z ∈ [-0.5, 0.5]
        // Cube B: x ∈ [0, 1], y ∈ [-0.5, 0.5], z ∈ [0.0, 0.5] (shares exact x=0, x=1, y=±0.5, z=0.5!)
        let cube_a = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }
            .build()
            .transformed(Mat4::from_translation(Vec3::new(0.5, 0.0, 0.0)));
        let cube_b = PrimitiveSpec::Cube { size: [1.0, 1.0, 0.5] }
            .build()
            .transformed(Mat4::from_translation(Vec3::new(0.5, 0.0, 0.25)));

        let union = csg_boolean(&cube_a, &cube_b, BooleanOp::Union);
        assert!((union.signed_volume() - 1.0).abs() < 0.05, "vol={}", union.signed_volume());
        assert_eq!(union.topology_diagnostics().non_finite_vertices, 0);

        let diff = csg_boolean(&cube_a, &cube_b, BooleanOp::Difference);
        assert!((diff.signed_volume() - 0.5).abs() < 0.05, "vol={}", diff.signed_volume());
        let d_aabb = diff.compute_aabb();
        assert!((d_aabb.min.z - (-0.5)).abs() < 1e-3 && d_aabb.max.z.abs() < 1e-3);

        let inter = csg_boolean(&cube_a, &cube_b, BooleanOp::Intersection);
        assert!((inter.signed_volume() - 0.5).abs() < 0.05, "vol={}", inter.signed_volume());
        let i_aabb = inter.compute_aabb();
        assert!(i_aabb.min.z.abs() < 1e-3 && (i_aabb.max.z - 0.5).abs() < 1e-3);
    }

    #[test]
    fn csg_boolean_nested_cube_inside_cube() {
        let outer = PrimitiveSpec::Cube { size: [2.0, 2.0, 2.0] }.build(); // vol 8
        let inner = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build(); // vol 1

        let union = csg_boolean(&outer, &inner, BooleanOp::Union);
        assert!((union.signed_volume() - 8.0).abs() < 0.1, "vol={}", union.signed_volume());

        let diff = csg_boolean(&outer, &inner, BooleanOp::Difference);
        assert!((diff.signed_volume() - 7.0).abs() < 0.1, "vol={}", diff.signed_volume());

        let inter = csg_boolean(&outer, &inner, BooleanOp::Intersection);
        assert!((inter.signed_volume() - 1.0).abs() < 0.05, "vol={}", inter.signed_volume());
    }

    #[test]
    fn csg_boolean_rotated_grazing_box_edge_contact() {
        let cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        let rotated = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }
            .build()
            .transformed(
                Mat4::from_translation(Vec3::new(0.4, 0.25, 0.0))
                    * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_4),
            );
        for op in [BooleanOp::Union, BooleanOp::Difference, BooleanOp::Intersection] {
            let out = csg_boolean(&cube, &rotated, op);
            let diag = out.topology_diagnostics();
            assert_eq!(diag.non_finite_vertices, 0);
            assert_eq!(diag.degenerate_triangles, 0);
            assert!(out.signed_volume() > 0.05, "op={op:?} vol={}", out.signed_volume());
        }
    }

    #[test]
    fn half_edge_quad_merge_skips_non_manifold_diagonal() {
        use bary_math::Vec2;
        // 3 coplanar triangles all sharing edge (0, 1) -> quad merge must NOT corrupt twins
        let mesh = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.0, 0.0, 1.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, -1.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, -0.5), Vec3::Y, Vec2::ZERO),
            ],
            vec![0, 1, 2, 1, 0, 3, 1, 0, 4],
        );
        let (he, diag) = HalfEdgeMesh::from_trimesh_checked(&mesh, true);
        assert!(diag.skipped_non_manifold_faces >= 1);
        he.validate_topology().expect("quad-merged non-manifold input must stay twin-valid");
    }

    #[test]
    fn half_edge_duplicate_directed_half_edge_only_rejected() {
        use bary_math::Vec2;
        // Two triangles with inconsistent orientation sharing directed edge (0->1) twice
        let mesh = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, -1.0, 0.0), Vec3::Y, Vec2::ZERO),
            ],
            vec![0, 1, 2, 0, 1, 3],
        );
        let (he, diag) = HalfEdgeMesh::from_mesh(&mesh);
        assert_eq!(diag.skipped_non_manifold_faces, 1);
        assert_eq!(he.faces.len(), 1);
        he.validate_topology().expect("must remain valid");
    }

    #[test]
    fn mesh_remove_degenerate_triangles_slivers_and_trailing_indices() {
        use bary_math::Vec2;
        let mut mesh = TriMesh::from_parts(
            vec![
                Vertex::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
                Vertex::new(Vec3::new(0.5, 0.0, 0.0), Vec3::Y, Vec2::ZERO), // collinear
            ],
            vec![
                0, 1, 2, // valid (area = 0.5)
                0, 3, 1, // collinear sliver (area = 0)
                0, 0, 2, // duplicate vertex index
                1, 2,    // trailing incomplete index pair!
            ],
        );
        let removed = mesh.remove_degenerate_triangles(1e-6);
        assert_eq!(removed, 2);
        assert_eq!(mesh.indices, vec![0, 1, 2]);
    }

    #[test]
    fn mesh_recalculate_normals_outward_open_sheet_unchanged_and_finite() {
        let mut plane = PrimitiveSpec::Plane {
            width: 2.0,
            depth: 2.0,
            subdivisions_x: 2,
            subdivisions_z: 2,
        }
        .build();
        // Zero out all normals intentionally, then recalculate
        for v in &mut plane.vertices {
            v.normal = [0.0, 0.0, 0.0];
        }
        let flipped = plane.recalculate_normals_outward();
        assert!(!flipped, "open sheet must not be flipped by signed volume heuristic");
        for v in &plane.vertices {
            let n = v.norm();
            assert!(n.is_finite() && (n.length() - 1.0).abs() < 1e-4);
            assert!(n.y > 0.99, "plane normal must stay +Y, got {n:?}");
        }
    }

    #[test]
    fn sah_bvh_exponential_skew_depth_capped_cleanly() {
        use bary_math::Vec2;
        // 128 exponentially scaled triangles along X (worst-case SAH skew stress test)
        let mut verts = Vec::new();
        let mut indices = Vec::new();
        for i in 0..128u32 {
            let x = 2.0f32.powi((i as i32) / 4 - 16) + (i as f32) * 1e-4;
            let base = verts.len() as u32;
            verts.push(Vertex::new(Vec3::new(x, 0.0, 0.0), Vec3::Z, Vec2::ZERO));
            verts.push(Vertex::new(Vec3::new(x + 0.01, 0.0, 0.0), Vec3::Z, Vec2::ZERO));
            verts.push(Vertex::new(Vec3::new(x, 0.01, 0.0), Vec3::Z, Vec2::ZERO));
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
        let mesh = TriMesh::from_parts(verts, indices);
        let bvh = MeshBvh::build(&mesh);
        assert!(!bvh.is_empty());
        assert_eq!(bvh.tri_indices.len(), 128);
        // Verify raycast hits the last triangle accurately
        let last_p = mesh.vertices[mesh.vertices.len() - 3].pos();
        let ray = Ray::new(last_p + Vec3::new(0.002, 0.002, 2.0), Vec3::NEG_Z);
        let hit = bvh.intersect_ray(&mesh, &ray, 0.0, 10.0).expect("must hit skewed triangle");
        assert!((hit.t - 2.0).abs() < 1e-3);
    }

    #[test]
    fn sculpt_all_seven_brushes_produce_finite_geometry() {
        let brushes = [
            SculptBrushKind::Draw,
            SculptBrushKind::Clay,
            SculptBrushKind::Smooth,
            SculptBrushKind::Grab,
            SculptBrushKind::Inflate,
            SculptBrushKind::Pinch,
            SculptBrushKind::Crease,
        ];
        for brush in brushes {
            let mut sphere = PrimitiveSpec::IcoSphere { radius: 1.0, subdivisions: 3 }.build();
            let stroke = SculptStroke {
                brush,
                points: vec![[1.0, 0.0, 0.0], [0.95, 0.2, 0.0]],
                radius: 0.45,
                strength: 0.12,
                falloff: BrushFalloff::Smooth,
                symmetry_x: true,
                symmetry_y: true,
                symmetry_z: false,
            };
            let res = apply_sculpt_stroke(&mut sphere, &stroke);
            assert!(res.affected_vertices > 0, "brush {brush:?} must displace vertices");
            for v in &sphere.vertices {
                assert!(v.pos().is_finite(), "brush {brush:?} produced NaN pos");
                assert!(v.norm().is_finite(), "brush {brush:?} produced NaN normal");
            }
        }
    }
}
