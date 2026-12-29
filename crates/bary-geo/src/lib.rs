//! Geometry, parametric primitives, SAH BVH, Half-Edge topology modeling,
//! solid CSG Booleans, high-poly parallel Sculpting, and Procedural Geometry Nodes.

pub mod assets;
pub mod boolean;
pub mod bvh;
pub mod collision;
pub mod half_edge;
pub mod mesh;
pub mod nodes;
pub mod physics;
pub mod primitives;
pub mod sculpt;

pub use assets::{
    CinemaAssetSpec, build_arch_window_wall, build_beveled_box, build_cad_lathe,
    build_cyber_facade, build_draped_curtain, build_faceted_blade, build_fluted_backdrop,
    build_helical_spring, build_involute_gear, build_jade_bowl, build_perfume_flacon_cap,
    build_perfume_flacon_collar, build_perfume_flacon_glass, build_perfume_flacon_liquid,
    build_sculpted_vase, build_spline_loft, build_studio_cyclorama, revolve_profile,
};
pub use boolean::{BooleanOp, compute_crease_normals, csg_boolean};
pub use bvh::{BvhHit, BvhNode, MeshBvh};
pub use collision::{
    MeshPenetrationResult, meshes_penetrate_bvh, point_inside_closed_mesh_bvh,
    raycast_world_mesh_bvh, transform_aabb, triangles_strictly_intersect,
};
pub use half_edge::{
    HalfEdgeBuildDiagnostics, HalfEdgeBuildError, HalfEdgeMesh, HalfEdgeTopologySummary,
};
pub use mesh::{MeshCleanReport, MeshTopologyStats, SpatialGridIndex, TopologyReport, TriMesh, Vertex};
pub use nodes::{
    GeoLink, GeoNode, GeoNodeError, GeoNodeGraph, GeoNodeKind, deform_taper_mesh,
    deform_twist_mesh, set_mesh_vertex_color,
};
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
            color: None,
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
            color: None,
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
    fn sculpt_all_ten_brushes_and_flatten_scrape_paint_behavior() {
        let brushes = [
            SculptBrushKind::Draw,
            SculptBrushKind::Clay,
            SculptBrushKind::Smooth,
            SculptBrushKind::Grab,
            SculptBrushKind::Inflate,
            SculptBrushKind::Pinch,
            SculptBrushKind::Crease,
            SculptBrushKind::Flatten,
            SculptBrushKind::Scrape,
            SculptBrushKind::Paint,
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
                color: Some([0.9, 0.1, 0.2, 1.0]),
            };
            let res = apply_sculpt_stroke(&mut sphere, &stroke);
            assert!(res.affected_vertices > 0, "brush {brush:?} must affect vertices");
            for v in &sphere.vertices {
                assert!(v.pos().is_finite(), "brush {brush:?} produced NaN pos");
                assert!(v.norm().is_finite(), "brush {brush:?} produced NaN normal");
            }
        }

        // Flatten pulls a spherical cap inward toward its local tangent plane
        let mut flat_sphere = PrimitiveSpec::IcoSphere { radius: 1.0, subdivisions: 4 }.build();
        let max_x_before = flat_sphere.vertices.iter().map(|v| v.position[0]).fold(0.0f32, f32::max);
        apply_sculpt_stroke(
            &mut flat_sphere,
            &SculptStroke {
                brush: SculptBrushKind::Flatten,
                points: vec![[1.0, 0.0, 0.0]],
                radius: 0.5,
                strength: 0.85,
                falloff: BrushFalloff::Smooth,
                symmetry_x: false,
                symmetry_y: false,
                symmetry_z: false,
                color: None,
            },
        );
        let max_x_after = flat_sphere.vertices.iter().map(|v| v.position[0]).fold(0.0f32, f32::max);
        assert!(max_x_after < max_x_before - 0.02, "Flatten must level peak toward local plane");

        // Paint symmetrically colors +X and -X poles without moving a single vertex position
        let mut paint_sphere = PrimitiveSpec::IcoSphere { radius: 1.0, subdivisions: 3 }.build();
        let pos_before: Vec<[f32; 3]> = paint_sphere.vertices.iter().map(|v| v.position).collect();
        apply_sculpt_stroke(
            &mut paint_sphere,
            &SculptStroke {
                brush: SculptBrushKind::Paint,
                points: vec![[1.0, 0.0, 0.0]],
                radius: 0.4,
                strength: 1.0,
                falloff: BrushFalloff::Smooth,
                symmetry_x: true,
                symmetry_y: false,
                symmetry_z: false,
                color: Some([0.1, 0.8, 0.2, 1.0]),
            },
        );
        let pos_after: Vec<[f32; 3]> = paint_sphere.vertices.iter().map(|v| v.position).collect();
        assert_eq!(pos_before, pos_after, "Paint brush must never displace vertex geometry");
        assert!(paint_sphere.vertices.iter().any(|v| v.position[0] > 0.9 && v.color[1] > 0.7 && v.color[0] < 0.3));
        assert!(paint_sphere.vertices.iter().any(|v| v.position[0] < -0.9 && v.color[1] > 0.7 && v.color[0] < 0.3));
    }

    #[test]
    fn geo_nodes_twist_taper_vertex_color_and_scatter_safety() {
        let mut g = GeoNodeGraph::new("TwistedTaperedTower");
        let n_box = g.add_node(
            "Tower",
            GeoNodeKind::Primitive {
                spec: PrimitiveSpec::Cube { size: [2.0, 6.0, 2.0] },
            },
        );
        let n_sub = g.add_node("Sub", GeoNodeKind::Subdivide { iterations: 2 });
        let n_taper = g.add_node("Taper", GeoNodeKind::Taper { axis: 1, factor: -0.5 });
        let n_twist = g.add_node("Twist", GeoNodeKind::Twist { axis: 1, angle_deg: 90.0 });
        let n_col = g.add_node(
            "GradColor",
            GeoNodeKind::SetVertexColor {
                color: [1.0, 0.1, 0.1, 1.0],
                top_color: Some([0.1, 0.2, 1.0, 1.0]),
                axis: 1,
            },
        );
        let n_out = g.add_node("Out", GeoNodeKind::Output);
        g.connect(n_box, n_sub, "geometry");
        g.connect(n_sub, n_taper, "geometry");
        g.connect(n_taper, n_twist, "geometry");
        g.connect(n_twist, n_col, "geometry");
        g.connect(n_col, n_out, "geometry");

        let mesh = g.evaluate().expect("evaluate twisted tapered tower");
        assert!(mesh.triangle_count() > 64);
        // Bottom cross-section stays wider than top cross-section after factor=-0.5 taper
        let max_r_bot = mesh
            .vertices
            .iter()
            .filter(|v| v.position[1] < -1.5)
            .map(|v| v.position[0].hypot(v.position[2]))
            .fold(0.0f32, f32::max);
        let max_r_top = mesh
            .vertices
            .iter()
            .filter(|v| v.position[1] > 1.5)
            .map(|v| v.position[0].hypot(v.position[2]))
            .fold(0.0f32, f32::max);
        assert!(max_r_bot > max_r_top * 1.4, "taper must narrow top ({max_r_top}) vs bottom ({max_r_bot})");
        // Gradient vertex color transitions from red bottom to blue top
        assert!(mesh.vertices.iter().any(|v| v.position[1] < -1.5 && v.color[0] > 0.8 && v.color[2] < 0.3));
        assert!(mesh.vertices.iter().any(|v| v.position[1] > 1.5 && v.color[2] > 0.8 && v.color[0] < 0.3));
    }

    #[test]
    fn high_poly_50k_uv_sphere_clean_diagnostics_bvh_and_1000_raycasts() {
        use std::time::Instant;

        // 256 segments x 102 rings => 51,712 triangles (> 50,000 tris)
        let mut mesh = PrimitiveSpec::UvSphere {
            radius: 2.0,
            segments: 256,
            rings: 102,
        }
        .build();
        assert!(
            mesh.triangle_count() >= 50_000,
            "expected >= 50k tris, got {}",
            mesh.triangle_count()
        );

        let t0 = Instant::now();
        let clean = mesh.clean_mesh(1e-5, 1e-10);
        let diag = mesh.topology_diagnostics();
        let bvh = MeshBvh::build(&mesh);
        let build_ms = t0.elapsed().as_secs_f64() * 1000.0;

        assert!(clean.remaining_triangles >= 50_000);
        assert_eq!(diag.non_finite_vertices, 0);
        assert_eq!(diag.out_of_bounds_indices, 0);
        assert_eq!(diag.degenerate_triangles, 0);
        assert!(!bvh.is_empty());

        let aabb = bvh.root_aabb();
        assert!(aabb.is_valid() && aabb.min.is_finite() && aabb.max.is_finite());
        assert!((aabb.min.x - (-2.0)).abs() < 0.05 && (aabb.max.x - 2.0).abs() < 0.05);
        assert!((aabb.min.y - (-2.0)).abs() < 0.05 && (aabb.max.y - 2.0).abs() < 0.05);

        // Cast 1,000 deterministic Fibonacci-sphere inward rays + grazing miss rays
        let t_ray = Instant::now();
        let golden_angle = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
        let mut hit_count = 0usize;
        for i in 0..1000u32 {
            let y = 1.0 - (i as f32 / 999.0) * 2.0;
            let r = (1.0 - y * y).max(0.0).sqrt();
            let theta = golden_angle * (i as f32);
            let dir_out = Vec3::new(theta.cos() * r, y, theta.sin() * r).normalize();
            // Every 10th ray is offset outside the sphere to exercise fast miss traversal
            let (origin, dir) = if i.is_multiple_of(10) {
                (dir_out * 6.0 + Vec3::new(0.0, 3.5, 0.0), -dir_out)
            } else {
                (dir_out * 6.0, -dir_out)
            };
            let ray = Ray::new(origin, dir);
            if let Some(hit) = bvh.intersect_ray(&mesh, &ray, 0.0, 50.0) {
                hit_count += 1;
                assert!(hit.t.is_finite() && hit.t > 0.0);
                assert!(hit.point.is_finite());
                assert!(hit.normal.is_finite() && (hit.normal.length() - 1.0).abs() < 1e-2);
                assert!(
                    (hit.point.length() - 2.0).abs() < 0.03,
                    "sphere hit radius mismatch: {}",
                    hit.point.length()
                );
            }
        }
        let ray_ms = t_ray.elapsed().as_secs_f64() * 1000.0;
        assert!(hit_count >= 850, "expected >=850 hits, got {hit_count}");
        assert!(build_ms < 10_000.0, "50k UV sphere build too slow: {build_ms:.1} ms");
        assert!(ray_ms < 5_000.0, "1000 raycasts too slow: {ray_ms:.1} ms");
    }

    #[test]
    fn high_poly_50k_procedural_terrain_clean_diagnostics_bvh_and_1000_raycasts() {
        use std::time::Instant;

        // 160 x 160 quads => 51,200 triangles (> 50,000 tris)
        let mut terrain = PrimitiveSpec::Plane {
            width: 40.0,
            depth: 40.0,
            subdivisions_x: 160,
            subdivisions_z: 160,
        }
        .build();
        assert_eq!(terrain.triangle_count(), 51_200);

        let height_fn = |x: f32, z: f32| -> f32 {
            1.8 * (x * 0.25).sin() * (z * 0.22).cos()
                + 0.65 * (x * 0.6 + z * 0.45).sin()
                + 0.25 * (x * 1.1 - z * 0.9).cos()
        };
        for v in &mut terrain.vertices {
            v.position[1] = height_fn(v.position[0], v.position[2]);
        }
        terrain.bump_generation();

        let t0 = Instant::now();
        let clean = terrain.clean_mesh(1e-5, 1e-10);
        let diag = terrain.topology_diagnostics();
        let bvh = MeshBvh::build(&terrain);
        let build_ms = t0.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(clean.remaining_triangles, 51_200);
        assert_eq!(diag.non_finite_vertices, 0);
        assert_eq!(diag.out_of_bounds_indices, 0);
        assert_eq!(diag.degenerate_triangles, 0);
        assert_eq!(diag.non_manifold_edges, 0);

        let aabb = bvh.root_aabb();
        assert!(aabb.is_valid() && aabb.min.is_finite() && aabb.max.is_finite());
        assert!(aabb.min.y > -3.5 && aabb.max.y < 3.5);

        // 1,000 vertical rays over the interior [-18, 18]^2 verifying heightfield accuracy
        let t_ray = Instant::now();
        let mut hits = 0usize;
        for i in 0..1000u32 {
            let gx = (i % 32) as f32;
            let gz = (i / 32) as f32;
            let x = -18.0 + (gx / 31.0) * 36.0;
            let z = -18.0 + (gz / 31.0) * 36.0;
            let ray = Ray::new(Vec3::new(x, 20.0, z), Vec3::NEG_Y);
            let hit = bvh
                .intersect_ray(&terrain, &ray, 0.0, 50.0)
                .expect("vertical terrain ray must hit");
            hits += 1;
            let expected_y = height_fn(x, z);
            assert!(hit.point.is_finite() && hit.normal.is_finite());
            assert!(
                (hit.point.y - expected_y).abs() < 0.08,
                "terrain height mismatch at ({x:.2},{z:.2}): hit={}, expected={}",
                hit.point.y,
                expected_y
            );
        }
        let ray_ms = t_ray.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(hits, 1000);
        assert!(build_ms < 10_000.0, "50k terrain build too slow: {build_ms:.1} ms");
        assert!(ray_ms < 5_000.0, "1000 terrain raycasts too slow: {ray_ms:.1} ms");
    }

    #[test]
    fn bvh_raycast_matches_brute_force_on_complex_mesh() {
        let mut mesh = PrimitiveSpec::Torus {
            major_radius: 1.2,
            minor_radius: 0.35,
            major_segments: 48,
            minor_segments: 24,
        }
        .build();
        mesh.append(
            &build_beveled_box([1.1, 0.8, 0.9], 0.08, 2)
                .transformed(Mat4::from_translation(Vec3::new(0.4, 0.2, -0.3))),
        );
        let bvh = MeshBvh::build(&mesh);

        let golden = std::f32::consts::PI * (3.0 - 5.0f32.sqrt());
        for i in 0..100u32 {
            let y = 1.0 - (i as f32 / 99.0) * 2.0;
            let r = (1.0 - y * y).max(0.0).sqrt();
            let th = golden * i as f32;
            let origin = Vec3::new(th.cos() * r, y, th.sin() * r) * 5.0;
            let ray = Ray::new(origin, -origin.normalize());

            let bvh_hit = bvh.intersect_ray(&mesh, &ray, 0.0, 50.0);

            let mut brute_t = f32::INFINITY;
            for tri in mesh.indices.chunks_exact(3) {
                let v0 = mesh.vertices[tri[0] as usize].pos();
                let v1 = mesh.vertices[tri[1] as usize].pos();
                let v2 = mesh.vertices[tri[2] as usize].pos();
                if let Some((t, _, _)) = ray.intersect_triangle(v0, v1, v2, 0.0, brute_t) {
                    brute_t = t;
                }
            }
            if brute_t.is_finite() {
                let bh = bvh_hit.expect("BVH missed a brute-force hit");
                assert!(
                    (bh.t - brute_t).abs() < 1e-4,
                    "ray {i}: bvh_t={} != brute_t={}",
                    bh.t,
                    brute_t
                );
            } else {
                assert!(bvh_hit.is_none(), "ray {i}: BVH false hit");
            }
        }
    }

    #[test]
    fn high_poly_geometry_nodes_and_bvh_pipeline_finite() {
        for graph in [
            GeoNodeGraph::preset_procedural_terrain(),
            GeoNodeGraph::preset_radial_temple(),
            GeoNodeGraph::preset_scattered_crystals(),
        ] {
            let mut mesh = graph.evaluate().expect("evaluate graph");
            let report = mesh.clean_mesh(1e-5, 1e-9);
            assert!(report.remaining_triangles > 0);
            let diag = mesh.topology_diagnostics();
            assert_eq!(diag.non_finite_vertices, 0);
            assert_eq!(diag.out_of_bounds_indices, 0);
            let bvh = MeshBvh::build(&mesh);
            assert!(bvh.root_aabb().is_valid());
            let center = bvh.root_aabb().center();
            let ray = Ray::new(center + Vec3::new(0.0, 30.0, 0.0), Vec3::NEG_Y);
            let _ = bvh.intersect_ray(&mesh, &ray, 0.0, 100.0);
        }
    }

    #[test]
    fn high_poly_rigid_and_xpbd_cloth_multi_step_stability() {
        let mut bodies: Vec<SolverBody> = (0..24u32)
            .map(|i| SolverBody {
                id: i as u64 + 1,
                pos: Vec3::new(
                    ((i % 6) as f32 - 2.5) * 0.9,
                    1.2 + (i / 6) as f32 * 1.1,
                    ((i % 4) as f32 - 1.5) * 0.9,
                ),
                vel: Vec3::new(((i % 3) as f32 - 1.0) * 0.5, 0.0, 0.0),
                inv_mass: 1.0,
                restitution: 0.45,
                friction: 0.5,
                collider: ColliderShape::Sphere { radius: 0.35 },
            })
            .collect();
        for _ in 0..120 {
            step_rigid_bodies(&mut bodies, Vec3::new(0.0, -9.81, 0.0), 0.0, 1.0 / 60.0);
        }
        for b in &bodies {
            assert!(b.pos.is_finite() && b.vel.is_finite());
            assert!(b.pos.y >= 0.34, "sphere penetrated floor: y={}", b.pos.y);
            assert!(b.pos.length() < 50.0, "sphere exploded: {:?}", b.pos);
        }

        let mut cloth_mesh = PrimitiveSpec::Plane {
            width: 2.5,
            depth: 2.5,
            subdivisions_x: 20,
            subdivisions_z: 20,
        }
        .build()
        .transformed(Mat4::from_translation(Vec3::new(0.0, 2.2, 0.0)));
        let mut cloth = ClothState::from_mesh(&cloth_mesh, &[0, 20], 0.94);
        let obs = [
            (Vec3::new(-0.4, 1.0, 0.0), 0.45),
            (Vec3::new(0.4, 1.0, 0.0), 0.45),
        ];
        for _ in 0..90 {
            cloth.step(&mut cloth_mesh, Vec3::new(0.0, -9.81, 0.0), 0.0, &obs, 1.0 / 60.0);
        }
        for v in &cloth_mesh.vertices {
            assert!(v.pos().is_finite() && v.norm().is_finite());
            assert!(v.pos().y >= -0.05 && v.pos().y < 5.0);
        }
    }

    #[test]
    fn csg_chained_3way_carved_altar_stays_compact_and_clean() {
        let base = PrimitiveSpec::Cube { size: [2.0, 2.0, 2.0] }.build(); // vol 8.0
        let cyl_x = PrimitiveSpec::Cylinder {
            radius: 0.55,
            height: 2.6,
            segments: 24,
        }
        .build()
        .transformed(Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2));
        let cyl_z = PrimitiveSpec::Cylinder {
            radius: 0.55,
            height: 2.6,
            segments: 24,
        }
        .build()
        .transformed(Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2));
        let top_bowl = PrimitiveSpec::UvSphere {
            radius: 0.65,
            segments: 20,
            rings: 10,
        }
        .build()
        .transformed(Mat4::from_translation(Vec3::new(0.0, 1.0, 0.0)));

        let s1 = csg_boolean(&base, &cyl_x, BooleanOp::Difference);
        let s2 = csg_boolean(&s1, &cyl_z, BooleanOp::Difference);
        let s3 = csg_boolean(&s2, &top_bowl, BooleanOp::Difference);

        let diag = s3.topology_diagnostics();
        let vol = s3.signed_volume();
        assert_eq!(diag.non_finite_vertices, 0);
        assert!(vol > 3.5 && vol < 6.5, "unexpected carved altar volume: {vol}");
        assert!(
            s3.triangle_count() < 4500,
            "3-way chained CSG exploded to {} tris (should stay compact < 4500!)",
            s3.triangle_count()
        );
        assert!(
            diag.non_manifold_edges <= 4,
            "too many non-manifold edges: {}",
            diag.non_manifold_edges
        );
    }

    #[test]
    fn native_cad_primitives_all_produce_valid_solid_geometry_and_bvh() {
        let specs = [
            CinemaAssetSpec::Lathe {
                profile: vec![[0.6, 0.0], [0.95, 0.05], [1.0, 0.25], [1.0, 0.65], [0.88, 0.72]],
                segments: 96,
                flute_count: 60,
                flute_amp: 0.018,
                flute_y_min: 0.22,
                flute_y_max: 0.66,
                cap_ends: true,
            },
            CinemaAssetSpec::SplineLoft {
                stations: vec![
                    vec![[-0.4, 0.0, -1.0], [0.4, 0.0, -1.0], [0.3, 0.3, -1.0], [-0.3, 0.3, -1.0]],
                    vec![[-0.6, 0.0, 0.0], [0.6, 0.0, 0.0], [0.45, 0.55, 0.0], [-0.45, 0.55, 0.0]],
                    vec![[-0.35, 0.05, 1.0], [0.35, 0.05, 1.0], [0.22, 0.28, 1.0], [-0.22, 0.28, 1.0]],
                ],
                subdiv_u: 3,
                subdiv_v: 3,
                closed_loop: true,
                cap_ends: true,
            },
            CinemaAssetSpec::InvoluteGear {
                teeth: 32,
                pitch_radius: 0.6,
                thickness: 0.08,
                bore_radius: 0.09,
                spokes: 5,
                rim_width: 0.09,
                spoke_width: 0.055,
                bevel: 0.008,
            },
            CinemaAssetSpec::HelicalSpring {
                turns: 4.5,
                inner_radius: 0.12,
                outer_radius: 0.42,
                height: 0.0,
                wire_radius: 0.012,
                steps_per_turn: 24,
                wire_sides: 8,
            },
            CinemaAssetSpec::HelicalSpring {
                turns: 3.0,
                inner_radius: 0.25,
                outer_radius: 0.25,
                height: 0.8,
                wire_radius: 0.03,
                steps_per_turn: 24,
                wire_sides: 8,
            },
            CinemaAssetSpec::FacetedBlade {
                length: 0.68,
                tail_length: 0.16,
                base_width: 0.08,
                tip_width: 0.006,
                ridge_height: 0.024,
            },
        ];

        for (idx, spec) in specs.iter().enumerate() {
            let mesh = spec.build();
            assert!(mesh.triangle_count() >= 12, "too few tris for spec #{idx}");
            let diag = mesh.topology_diagnostics();
            assert_eq!(diag.non_finite_vertices, 0, "NaN vertices in spec #{idx}");
            assert!(
                mesh.signed_volume() > 0.0,
                "negative/zero volume in spec #{idx}: {}",
                mesh.signed_volume()
            );
            let bvh = MeshBvh::build(&mesh);
            assert!(!bvh.is_empty());
        }
    }

    #[test]
    fn beveled_box_thin_architectural_glass_has_zero_normal_pillowing() {
        let pane = CinemaAssetSpec::BeveledBox {
            size: [2.8, 3.2, 0.03],
            bevel: 0.004,
            segments: 2,
        }
        .build();
        let mut interior_front = 0usize;
        let mut exact_planar = 0usize;
        for v in &pane.vertices {
            // Every vertex strictly inside the flat +Z glass face (at least 1cm inside edge)
            if v.position[2] > 0.014 && v.position[0].abs() < 1.38 && v.position[1].abs() < 1.58 {
                interior_front += 1;
                if v.normal[2] > 0.9999 {
                    exact_planar += 1;
                }
            }
        }
        assert!(interior_front >= 9, "expected flat interior grid vertices, got {interior_front}");
        assert_eq!(
            exact_planar, interior_front,
            "thin beveled glass pane must have zero normal pillowing across flat interior ({exact_planar}/{interior_front})"
        );
    }

    #[test]
    fn half_edge_and_csg_boolean_preserve_and_interpolate_vertex_colors() {
        // 1. Gradient vertex-colored cube: Y <= 0 is red [1, 0.1, 0.1], Y > 0 is blue [0.1, 0.2, 1]
        let mut cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        for v in &mut cube.vertices {
            v.color = if v.position[1] > 0.0 {
                [0.1, 0.2, 1.0, 1.0]
            } else {
                [1.0, 0.1, 0.1, 1.0]
            };
        }

        let he = HalfEdgeMesh::from_trimesh(&cube, true);
        let top = he.select_faces_by_normal(bary_math::Vec3::Y, 0.9);
        let extruded = he.extrude_faces(&top, 0.5, None);
        let inset = extruded.inset_faces(&extruded.select_faces_by_normal(bary_math::Vec3::Y, 0.9), 0.25, 0.0);
        let beveled = inset.bevel(0.15, 1);
        let subdiv = beveled.catmull_clark_subdivide(1);
        let mirrored = subdiv.mirror(0, true);
        let out_mesh = mirrored.to_trimesh(false);

        let top_v = out_mesh.vertices.iter().filter(|v| v.position[1] > 0.7).collect::<Vec<_>>();
        let bot_v = out_mesh.vertices.iter().filter(|v| v.position[1] < -0.3).collect::<Vec<_>>();
        assert!(!top_v.is_empty() && !bot_v.is_empty());
        assert!(
            top_v.iter().all(|v| v.color[2] > 0.7 && v.color[0] < 0.35),
            "Top extruded/beveled/subdivided vertices must stay blue"
        );
        assert!(
            bot_v.iter().all(|v| v.color[0] > 0.7 && v.color[2] < 0.35),
            "Bottom vertices must stay red"
        );
        // Subdivided mid-height vertices must smoothly interpolate between red & blue (never wiped to white!)
        let has_blended = out_mesh
            .vertices
            .iter()
            .any(|v| v.color[0] > 0.35 && v.color[0] < 0.75 && v.color[2] > 0.35 && v.color[2] < 0.75);
        assert!(has_blended, "Catmull-Clark/bevel midpoints must interpolate vertex colors");

        // 2. CSG difference between crimson body and emerald cutter preserves both operand colors!
        let mut body = PrimitiveSpec::Cube { size: [2.0, 2.0, 2.0] }.build();
        for v in &mut body.vertices {
            v.color = [0.95, 0.15, 0.10, 1.0];
        }
        let mut cutter = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }
            .build()
            .transformed(bary_math::Mat4::from_translation(bary_math::Vec3::new(0.6, 0.6, 0.6)));
        for v in &mut cutter.vertices {
            v.color = [0.10, 0.90, 0.30, 1.0];
        }
        let csg = csg_boolean(&body, &cutter, BooleanOp::Difference);
        assert!(
            csg.vertices.iter().any(|v| v.color[0] > 0.85 && v.color[1] < 0.25),
            "CSG exterior must preserve crimson operand vertex colors"
        );
        assert!(
            csg.vertices.iter().any(|v| v.color[1] > 0.80 && v.color[0] < 0.25),
            "CSG carved pocket must preserve emerald cutter vertex colors"
        );
    }
}
