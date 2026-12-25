# Bary Studio `v1.0.0` Release Notes

**Release Date**: 2026-12-25  
**Workspace Version**: `1.0.0` (all 8 acyclic Rust crates synchronized)  
**Target Architecture**: Pure Rust (Edition 2024, `rustc 1.97.1`) · `wgpu 30` (Metal / Vulkan / DX12) · `egui_dock` · JSON-RPC 2.0 MCP  

---

## 1. Executive Summary

`v1.0.0` marks the first public production release of **Bary Studio** — completing three consecutive hardening cycles (`v0.2.0` cross-repo interchange & safety invariants → `v0.3.0` geometry/WGSL/I/O industrial hardening → `v1.0.0` zero-warning Clippy enforcement, high-poly & chaos stress verification, reproducible sub-second killer demo, cross-platform CI, and bilingual release documentation).

Every metric reported below was **directly measured on Apple M1 (macOS arm64, 8-core Metal GPU)** from the tagged `v1.0.0` release build.

---

## 2. Verified Release Metrics

### 2.1 Zero-Warning Clippy & Release Binary

| Verification Gate | Command | Verified Result |
| :--- | :--- | :--- |
| **Strict Clippy Gate** | `cargo clippy --workspace --all-targets -- -D warnings` | **0 warnings** (95 pre-existing warnings eliminated across all 8 crates, binary, examples & tests), exit `0` |
| **Full Workspace Tests** | `cargo test --workspace` | **103 passed, 0 failed, 0 ignored** (up from 30 in `v0.1.0` and 81 in `v0.3.0`) |
| **Release Binary Build** | `cargo build --release --bin bary-studio` | `target/release/bary-studio` — **`19,776,960 bytes`** (**`18.86 MiB`** / `19.78 MB`) |

### 2.2 Automated Test Breakdown Across All 8 Crates (103 Total)

| Crate | Tests (`v0.3.0` → `v1.0.0`) | Key Production Suites Added in `v1.0.0` |
| :--- | :---: | :--- |
| `bary-math` | `4 → 6` | `Transform::validate`/`sanitized` NaN/Inf/zero-quat recovery; AABB intersection volume & `wgpu` `[0,1]` orthographic NDC verification |
| `bary-geo` | `25 → 30` | **51,712-tri UV sphere** & **51,200-tri procedural terrain** `clean_mesh` + `topology_diagnostics` + `MeshBvh::build` + **2,000 raycasts** (0 NaNs, finite bounds); brute-force vs SAH BVH exactness; GeoNodeGraph BVH pipeline; 24-body rigid + 20×20 XPBD cloth multi-step stability |
| `bary-scene` | `4 → 6` | 32-link deep hierarchy world-matrix & cycle-rejection stress; MTV penetration separation accuracy |
| `bary-command` | `5 → 10` | **320+ mixed-command Undo/Redo chaos suite** (create, transform, reparent, CSG, material edit, delete) with strict `max_history_depth` cap + multi-pass deterministic fingerprint equality + 0 orphans + 0 cycles; CSG `delete_cutter` child-reparenting fix test; batch atomic rollback & dynamic history resizing |
| `bary-io` | `21 → 23` | `BarySceneIR v1` byte-identical determinism & `-0.0` normalization; industrial pedestal IR + `.glb` + `< 40 KB` Bary Web HTML round-trip |
| `bary-render` | `12 → 12` | Live headless Metal Naga compilation of all 9 WGSL shaders, 16-byte struct alignment static asserts, `0×0` guard, PBR/PathTrace/SVGF/TIR/firefly tests |
| `bary-mcp` | `10 → 16` | **55+ payload adversarial JSON-RPC 2.0 chaos suite** asserting 0 panics and exact `-32700` / `-32600` / `-32601` / `-32602` error codes; notification silence & ID echo; 72-tool schema completeness; industrial pedestal audit/autofix; 4-thread concurrent dispatcher stress; JSON-RPC `scene_batch` `dry_run` & rollback |
| `bary-app` | `0` *(bin + 3 examples)* | Verified via `cargo clippy --all-targets`, `cargo build --release`, and live execution of `killer_demo_30s` |
| **Total** | **`81 → 103`** | **100% passing (`0` failures)** |

### 2.3 Reproducible 30-Second Killer Demo (`crates/bary-app/examples/killer_demo_30s.rs`)

Executed via `cargo run --release --example killer_demo_30s` on **Apple M1 (Metal)**:

- **Scene Construction (`CommandEngine`)**: Industrial Robotic Display Pedestal (`8 entities, 1,700 triangles`, with intentional `InspectionHousing` penetration + floating `CalibrationBlock`) built in **`0.81 ms`**.
- **Headless GPU Init**: `Apple M1 (Metal)` initialized in **`952.81 ms`**.
- **Autonomous `ai_audit_scene`**: Caught both defects (`["overlap", "floating"]`) with quality score **`82/100`** in **`0.50 ms`**.
- **Deterministic `ai_autofix_scene`**: Applied **2 fixes** in a single undoable transaction, raising quality score **`82 → 100/100 (+18)`** with 0 remaining overlap/floating issues in **`1.25 ms`**.
- **Real GPU PBR Frame (`BaryRenderer`)**: `1280×720` 4× MSAA PBR rendered in **`9.80 ms`** (`18.38 ms` including `103.5 KB` PNG readback & encode).
- **Multi-Format Exports (`6.55 ms` total)**:
  - Canonical `bary.scene.v1` JSON (`pedestal_scene.bary.json`): **`11,412 bytes` (`11.14 KB`)**
  - Binary glTF 2.0 (`pedestal_scene.glb`): **`67,152 bytes` (`65.58 KB`)**
  - Single-file interactive Bary Web HTML (`pedestal_showcase.html`): **`20,408 bytes` (`19.93 KB` — within `< 40 KB` budget)**
- **Total End-to-End Wall Time**: **`980.80 ms` (`0.981 s`)** — all outputs written to `std::env::temp_dir()` (or `--out <DIR>`), keeping the git working tree completely clean.

---

## 3. Production Bugs Caught & Resolved Across `v0.2.0` → `v1.0.0`

1. **`v1.0.0` — CSG `delete_cutter` Child-Orphaning & Self-Delete Guard (`crates/bary-command/src/lib.rs`)**:
   - Discovered while verifying zero-orphan invariants for the 320+ step Undo/Redo chaos suite: `Command::MeshBoolean { delete_cutter: true }` previously removed `cutter_entity_id` directly from `scene.entities` without promoting children to `cutter_parent` and without guarding `cutter_entity_id == target_entity_id`. Fixed to reparent children cleanly before removal and guard self-deletion.
2. **`v1.0.0` — Strict JSON-RPC 2.0 Error Code Classification (`crates/bary-mcp/src/server.rs`, `tools.rs`)**:
   - Separated raw JSON syntax parsing (`-32700` Parse Error) from JSON-RPC 2.0 structural request validation (`-32600` Invalid Request for non-objects, wrong `jsonrpc` version, invalid `id` types, missing/empty `method`, or non-structured `params`), unknown methods (`-32601`), invalid `tools/call` & `resources/read` parameters and unknown tool names (`-32602` per MCP 2025-03-26 spec), and runtime tool errors (`result.isError: true`).
3. **`v1.0.0` — Zero-Warning Clippy Hygiene (95 Warnings Fixed Across All 8 Crates)**:
   - Eliminated all `collapsible_if`, `needless_range_loop`, `ptr_arg`, `manual_is_multiple_of`, `unnecessary_cast`, `for_kv_map`, `field_reassign_with_default`, `doc_lazy_continuation`, `derivable_impls`, and `too_many_arguments` warnings across lib, bin, test, and example targets.
4. **`v0.3.0` — Geometry, GPU Path Tracer & Asset I/O Hardening**:
   - Upgraded CSG BSP splitting to `f64` with coplanar normal tie-breaking, grazing-sheet suppression, and empty-operand fixes; added non-manifold-safe Half-Edge construction; guarded SAH BVH against 2,000+ coincident-centroid stack overflow; guarded XPBD/Rigid/Sculpt against `dt <= 0` and NaN inputs.
   - Added IEEE-754 `bitcast<u32>` NaN/Inf sanitization across WGSL PBR, PathTrace, SVGF, À-Trous, and PostProcess shaders, plus dielectric TIR guards, indirect firefly clamping, bounded `MAX_BVH_ITERS = 2048` traversal, compile-time 16-byte GPU struct assertions, and `0×0` surface guards.
   - Hardened glTF 2.0 negative-scale determinant factoring, sparse accessors, and KHR material extensions; replaced naive fan triangulation in OpenUSD/OBJ with 3D Newell ear-clipping for concave N-gons and FNV-1a UTF-8/CJK USD identifier disambiguation.
5. **`v0.2.0` — Interchange, Scene Safety & Governance**:
   - Introduced lossless `BarySceneIR v1` (`bary.scene.v1`), `< 40 KB` Bary Web HTML export, arbitrary-depth hierarchy cycle guards (`SceneError::ParentCycle`), `Transform::validate()`/`sanitized()`, bounded Undo/Redo memory caps (`DEFAULT_MAX_HISTORY_DEPTH = 200`), hardened `ai_audit_scene` + transactional `ai_autofix_scene`, and Three-Layer Open-Core governance.

---

## 4. CI/CD & Ecosystem Governance

- **GitHub Actions CI ([`.github/workflows/ci.yml`](../.github/workflows/ci.yml))**:
  - `linux` job (`ubuntu-latest`): `cargo check --workspace --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, headless core tests (`bary-math`, `bary-geo`, `bary-scene`, `bary-command`, `bary-io`, `bary-mcp`), and `cargo build --release --bin bary-studio`.
  - `macos` job (`macos-latest`): full check + zero-warning Clippy + full `cargo test --workspace` (including Metal GPU & WGSL Naga validation) + release build + `killer_demo_30s` smoke test.
- **Documentation & Governance**:
  - Bilingual showcase: [`README.md`](../README.md) & [`README.zh-CN.md`](../README.zh-CN.md)
  - Architecture & Three-Layer Open-Core boundary: [`ARCHITECTURE.md`](../ARCHITECTURE.md)
  - Dual-licensing: [`LICENSE`](../LICENSE) (MIT OR Apache-2.0) & [`LICENSE-COMMERCIAL.md`](../LICENSE-COMMERCIAL.md)
