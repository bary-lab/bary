//! Geometry, parametric primitives, SAH BVH, and (Phase 2+) Half-Edge topology,
//! sculpting, procedural geometry nodes, and physics solvers.

pub mod bvh;
pub mod mesh;
pub mod primitives;

pub use bvh::{BvhHit, BvhNode, MeshBvh};
pub use mesh::{MeshTopologyStats, TriMesh, Vertex};
pub use primitives::PrimitiveSpec;

#[cfg(test)]
mod tests {
    use super::*;
    use prism_math::{Ray, Vec3};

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
            // Closed primitives should have zero non-manifold edges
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
    fn high_poly_bvh_builds_fast() {
        let mesh = PrimitiveSpec::IcoSphere { radius: 1.0, subdivisions: 5 }.build();
        assert_eq!(mesh.triangle_count(), 20_480);
        let bvh = MeshBvh::build(&mesh);
        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::NEG_Z);
        let hit = bvh.intersect_ray(&mesh, &ray, 0.0, 100.0).expect("must hit icosphere");
        assert!((hit.t - 4.0).abs() < 1e-2);
    }
}
