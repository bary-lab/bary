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
pub use half_edge::{HalfEdgeMesh, HalfEdgeTopologySummary};
pub use mesh::{MeshTopologyStats, TriMesh, Vertex};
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
    use prism_math::{Mat4, Ray, Vec3};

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
}
