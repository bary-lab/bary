# Changelog

All notable changes to **Bary Studio** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.3.0] - 2026-12-25

### Fixed & Hardened
- **`bary-geo` — Coplanar CSG Booleans, Non-Manifold BMesh, SAH BVH, XPBD Physics & Sculpting**:
  - **f64 Coplanar & Grazing CSG Engine (`crates/bary-geo/src/boolean.rs`)**: Upgraded internal BSP plane classification and polygon splitting from `f32` to `f64` with deterministic coplanar normal-alignment tie-breaking, balanced 7-candidate pivot selection, exact fast-paths for empty and disjoint operands (fixing historical empty-operand inversion bugs in `Difference`/`Intersection`), zero-volume 2D grazing-sheet suppression on face-touching `Intersection`, and automatic post-boolean mesh cleanup (sliver stripping, epsilon vertex welding, outward winding verification).
  - **Production Mesh Hygiene (`crates/bary-geo/src/mesh.rs`)**: Added `TriMesh::weld_vertices(eps)` (27-neighbor metric spatial hash immune to grid-seam misses), `remove_degenerate_triangles(area_eps)`, `recalculate_normals_outward()` (finite-safe normalization with closed-manifold signed-volume orientation repair), `clean_mesh(weld_eps, area_eps) -> MeshCleanReport`, `compact_vertices()`, and `topology_diagnostics() -> TopologyReport` (counting boundary edges, non-manifold edges `>= 3` faces, degenerate triangles, non-finite vertices, and out-of-bounds indices).
  - **Non-Manifold Half-Edge Defense (`crates/bary-geo/src/half_edge.rs`)**: Added `HalfEdgeMesh::from_mesh`, `try_from_mesh`, `from_trimesh_checked`, and `from_polygons_checked` with `HalfEdgeBuildDiagnostics` & `HalfEdgeBuildError`. Rejects duplicate directed half-edges, edges with 3+ incident faces, out-of-bounds indices, NaN vertices, and zero-area polygons so half-edge twin symmetry can never be corrupted and `validate_topology()` always holds. Restricted coplanar quad merging to strictly 2-incident manifold diagonals.
  - **SAH BVH Degenerate Centroid Guard (`crates/bary-geo/src/bvh.rs`)**: Filtered non-finite and out-of-bounds triangles prior to build, added an immediate leaf fallback when centroid bounding boxes collapse to zero extent (handles 2,000+ coincident-centroid triangles in 1 node with zero stack overflow), capped maximum tree depth at `26` (fitting inside both CPU and Metal GPU traversal stacks), and guarded ray traversal against NaN rays and corrupt indices.
  - **XPBD Cloth, Rigid-Body & Sculpt Stability (`crates/bary-geo/src/physics.rs`, `sculpt.rs`)**: Guarded `step_rigid_bodies` and `ClothState::step` against `dt <= 0`, non-finite/huge `dt` (substep clamping), zero-mass / coincident XPBD distance constraints (`denom <= 1e-8`), and NaN/Inf velocity/position/obstacle propagation. Guarded `apply_sculpt_stroke` against `radius <= 0` / NaN, NaN strength, empty meshes, non-finite hit points, and out-of-bounds indices.
- **`bary-render` & `bary-app` — Cycles-Class NaN-Free Path Tracer, SVGF, Dielectric TIR & `wgpu` Guards**:
  - **WGSL Fast-Math-Immune NaN/Inf Sanitization (`pathtrace.wgsl`, `svgf.wgsl`, `denoise.wgsl`, `pbr.wgsl`, `postprocess.wgsl`)**: Added IEEE-754 `bitcast<u32>` finite guards (`is_finite_f32`, `sanitize_f32`, `sanitize_vec3`, `safe_normalize`) across BSDF evaluation (fixing backlit `wo + wi == 0` NaN), tangent/ONB construction, indirect accumulation, SVGF temporal blending, À-Trous denoiser weights, and AgX/ACES post-processing to eliminate NaN tile poisoning.
  - **Indirect Firefly Clamping, Dielectric TIR & Double-Sided Normals**: Added bounce-aware indirect firefly clamping (`bounce >= 1`) preserving full direct emission dynamic range, explicit front/back `eta` switching with Total Internal Reflection (`sin²θ_t >= 1.0`) reflection guard without `sqrt` NaN, and accurate `front_facing` backface normal flipping in both `pbr.wgsl` and `pathtrace.wgsl`.
  - **Bounded GPU BVH Traversal Cap**: Added `MAX_BVH_ITERS = 2048` and strict buffer-index bounds checks inside WGSL `trace_ray` to prevent infinite loops or GPU TDR timeouts on degenerate BVH data.
  - **`wgpu` 16-Byte Alignment & Zero-Size (`0×0`) Surface Guards (`types.rs`, `renderer.rs`, `pathtracer.rs`, `bary-app/src/app.rs`)**: Added compile-time `const _: () = assert!(size_of::<...>() % 16 == 0)` checks for every GPU uniform and storage struct (`CameraUniform`, `ShadowUniform`, `GpuLight`, `ModelUniform`, `MaterialUniform`, `BvhNode`, `PtParams`, `GpuInstance`, `GpuTri`, `GpuPtMaterial`, `GpuPtLight`, `SvgpParams`, `PostParams`). Added `0×0` render-target and window-minimization guards across `ViewportTarget::resize`, `BaryRenderer`, `GpuPathTracer`, and `BaryDesktopApp`, plus trailing-index and empty-scene protections.
- **`bary-io` — glTF 2.0, OpenUSD & Wavefront OBJ Production Conformance**:
  - **glTF 2.0 (`crates/bary-io/src/gltf_io.rs`)**: Added exact negative-scale determinant factoring (`M = (M * F) * F`) preserving outward CCW winding & normals across single, nested, and double-mirrored node hierarchies on both import and export; full bounds-checked `accessor.sparse` patching with and without base `bufferView`; round-trip conformance for `doubleSided`, `alphaMode` (`OPAQUE`/`MASK`/`BLEND`), `alphaCutoff`, `KHR_materials_emissive_strength`, `KHR_materials_transmission`, and `KHR_materials_ior`; and zero-panic defensive GLB/glTF framing, overflow, and allocation-cap validation.
  - **OpenUSD (`.usda`) (`crates/bary-io/src/usd.rs`, `triangulate.rs`)**: Replaced naive triangle-fan triangulation with a 3D Newell-projected ear-clipping triangulator supporting arbitrary concave and convex N-gons; upgraded `sanitize_usd_ident` with deterministic FNV-1a disambiguation for collision-free UTF-8 / CJK prim names; added emissive/opacity round-trip support and negative/OOB/NaN array guards.
  - **Wavefront OBJ (`crates/bary-io/src/obj.rs`)**: Hardened negative relative index resolution against `i64::MIN` overflow, wired concave N-gon ear-clipping triangulation, and fixed missing-normal detection so normal-less `.obj` meshes accurately recompute geometric normals instead of inheriting default `+Y`.

### Testing
- Expanded automated workspace test coverage from **30** to **80+ passing tests**, including real `wgpu`/Naga validation of all 9 WGSL shaders on live headless Metal, coplanar/grazing/identical/empty CSG suites, non-manifold Half-Edge twin verification, 2,000-triangle coincident-centroid BVH stress tests, XPBD NaN/bad-`dt` resilience, 48+ adversarial malformed GLB/glTF mutations, concave OpenUSD/OBJ ear-clipping geometry proofs, and 36+ adversarial JSON-RPC MCP payloads.

---

## [0.2.0] - 2026-12-25

### Added
- **Bi-Directional `BarySceneIR v1` Interchange (`crates/bary-io/src/bary_ir.rs`)**:
  - Full lossless export and import matching the shared cross-repo `bary.scene.v1` camelCase contract (`schema: "bary.scene.v1"`, `version: "1.0.0"`) for 1:1 parity with [`bary`](https://github.com/bary-lab/bary).
  - Preserves stable IDs, transforms (`position`, `rotationQuat`, `scale`), parent hierarchies, PBR materials (`baseColor`, `metallic`, `roughness`, `emissive`, `emissiveStrength`, `ior`, `transmission`, `alphaMode`, `alphaCutoff`, `doubleSided`), lights, cameras, physics metadata, exact local AABB bounds (`boundsMin`/`boundsMax`), and both parametric primitives and `meshInline` geometry.
  - Deterministic key ordering (`BTreeMap` parameter maps, signed-zero normalization, ID-sorted collections) for razor-clean `.bary.json` Git diffs.
- **Self-Contained Bary Web HTML Exporter (`crates/bary-io/src/web_export.rs`)**:
  - `export_scene_to_bary_web_html(&Scene, title)` produces a zero-external-dependency, `< 40 KB` single-file HTML5 showcase embedding canonical `bary.scene.v1` JSON, an interactive 3D orbit/wireframe viewport, and a live Scene IR tree & JSON inspector.
- **Scene Graph Safety & Undo Memory Governance**:
  - `Scene::set_parent` hierarchy cycle guard rejecting self-parenting, nonexistent parents, and arbitrary-depth cycles (`A -> B -> ... -> A`) with typed `SceneError::ParentCycle` / `SceneError::EntityNotFound`, plus visited-set cycle breaking in `world_matrix` and `is_effectively_visible`.
  - `Transform::validate()` / `Transform::sanitized()` and `Scene::set_entity_transform` rejecting non-finite (`NaN`/`Inf`) positions, scales, and zero-length quaternions across both `bary-scene` and `bary-command`.
  - Configurable `CommandEngine` Undo/Redo memory cap (`DEFAULT_MAX_HISTORY_DEPTH = 200`, `with_max_history_depth`, `max_history_depth`, `set_max_history_depth`) to prevent unbounded RAM growth during autonomous AI agent sessions.
  - Added `AlphaMode` (`Opaque`, `Mask`, `Blend`) and `alpha_cutoff` to `PbrMaterial`.
- **Hardened `verify-3d` Audit, Deterministic Auto-Fix & 4 New MCP Tools (72 Total)**:
  - Upgraded `ai_audit_scene` to detect and score mesh penetrations with exact MTV separation vectors, floating ungrounded entities with exact Y drop deltas, per-entity non-manifold edges and degenerate zero-area triangle counts, negative-determinant scales and non-finite transforms, camera frustum near-plane clipping / out-of-view entities, and dark/overexposed lighting.
  - Added `ai_autofix_scene` MCP tool to deterministically repair transforms, strip degenerate zero-area triangles, ground floating entities, separate mild penetrations via MTV, fix lighting/camera framing in one undoable transaction, and report before/after quality scores.
  - Added `export_bary_ir`, `import_bary_ir` (undoable via command bus), and `export_bary_web_html` MCP tools.
- **Three-Layer Open-Core & Dual-License Governance**:
  - Added [`ARCHITECTURE.md`](./ARCHITECTURE.md), [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md), [`CONTRIBUTING.md`](./CONTRIBUTING.md), [`SECURITY.md`](./SECURITY.md), and `CHANGELOG.md`.

### Changed
- Standardized all 8 acyclic workspace crates (`bary-math` → `bary-app`) on version `0.2.0`.
- Extended `OverlapReport` with `mtv` (Minimum Translation Vector) and `penetration_depth`.

---

## [0.1.0] - 2026-12-25

### Added
- Initial **Bary Studio** 8-crate pure-Rust 3D creation engine & desktop workbench (`wgpu` + `egui_dock`).
- Cinema GPU Compute Path Tracer (Principled BSDF v2, physical area lights, RIS+MIS, Nishita sky, heterogeneous volumetric fog, SVGF temporal + À-Trous denoiser, AgX Punchy bloom, 6-channel AOVs).
- Half-Edge topological modeling, exact CSG Booleans, Rayon multi-core sculpting, visual Geometry Nodes & Shader Nodes, keyframe animation, LBS skeletal rigging, Rigid-Body & XPBD Cloth physics.
- Industrial I/O for glTF 2.0 (`.glb`/`.gltf`), Pixar OpenUSD (`.usda`), Wavefront (`.obj`), and `.barys` project files.
- Native JSON-RPC 2.0 MCP Server (stdio + Streamable HTTP) with 68 structured tools.
