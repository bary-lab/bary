# Bary Studio `v1.0.0`

**AI-native, headless-first, pure-Rust 3D creation engine & desktop workbench built on `wgpu` (Apple Metal / Vulkan / DX12) and `egui_dock` — featuring a Cinema GPU Compute Path Tracer (`2.59×–3.73×` faster than Blender 5.3.1 Cycles on Apple M1 Metal), 72 deterministic MCP tools, autonomous `verify-3d` audit & autofix, lossless `bary.scene.v1` interchange, and `< 40 KB` Web HTML export to [Bary](https://github.com/bary-lab/bary).**

[简体中文](./README.zh-CN.md) · [Release Notes (`v1.0.0`)](./docs/RELEASE_NOTES_v1.0.0.md) · [Architecture & Governance](./ARCHITECTURE.md) · [Changelog](./CHANGELOG.md) · [Commercial License](./LICENSE-COMMERCIAL.md) · [Contributing](./CONTRIBUTING.md) · [Security](./SECURITY.md)

> **Part of the [Bary Lab](https://github.com/bary-lab) Ecosystem** — Create with AI in **Bary Studio** (`18.86 MiB` native Rust binary), ship to the Web via canonical `bary.scene.v1` IR & [**Bary**](https://github.com/bary-lab/bary).

---

## Release Highlights (`v1.0.0`)

- **Production-Hardened Quality Bar**: **0 warnings** under `cargo clippy --workspace --all-targets -- -D warnings`, **103 automated workspace tests** (0 failures) including live headless Metal WGSL/Naga shader compilation, 50,000+ triangle BVH stress suites, 320+ command Undo/Redo chaos verification, and a 55+ payload adversarial JSON-RPC 2.0 chaos suite.
- **Reproducible Sub-Second Killer Demo (`killer_demo_30s`)**: Builds an industrial robotic display pedestal with intentional overlap & floating defects, catches and auto-repairs both (`82 → 100/100`), renders a real `1280×720` 4× MSAA Metal PBR frame, and exports canonical `bary.scene.v1` JSON + `.glb` + a `19.93 KB` single-file interactive Bary Web HTML viewer — all in **`0.981 s`** end-to-end on Apple M1 Metal.
- **72 Deterministic MCP Tools**: Full JSON-RPC 2.0 compliance (`-32700` / `-32600` / `-32601` / `-32602`), atomic `scene_batch` with `dry_run` & rollback, bounded Undo/Redo memory cap, `ai_audit_scene`, `ai_autofix_scene`, `export_bary_ir`, `import_bary_ir`, and `export_bary_web_html`.
- **Cross-Platform GitHub Actions CI**: Automated Linux + macOS workflow ([`.github/workflows/ci.yml`](./.github/workflows/ci.yml)) enforcing zero-warning Clippy, headless core suites, macOS Metal GPU tests, and release builds.

---

## Reproducible 30-Second Killer Demo (Verified on Apple M1 Metal)

Run the entire AI-build → audit → autofix → GPU PBR render → multi-format export pipeline in one command (writes artifacts to your system temp directory or `--out <DIR>` so your workspace stays clean):

```bash
cargo run --release --example killer_demo_30s
```

Real measured output (`v1.0.0`, Apple M1 8-core Metal GPU):

| Pipeline Stage | Measured Result |
| :--- | :--- |
| **1. Build Industrial Robotic Pedestal** (`8 entities, 1,700 tris`, intentional overlap + floating defects) | `0.81 ms` |
| **2. Headless Metal GPU Context Init** (`Apple M1 / Metal`) | `952.81 ms` |
| **3. `ai_audit_scene`** (catches `overlap` w/ MTV + `floating` w/ drop delta) | `0.50 ms` · score **`82/100`** |
| **4. `ai_autofix_scene`** (separates penetration + grounds calibration block in 1 undoable tx) | `1.25 ms` · score **`82 → 100/100 (+18)`** |
| **5. `BaryRenderer` 4× MSAA PBR Render** (`1280×720` + PNG encode) | **`9.80 ms`** GPU (`18.38 ms` incl. `103.5 KB` PNG) |
| **6. Multi-Format Export** (`bary.scene.v1` + `.glb` + Bary Web HTML) | **`6.55 ms`** total:<br>• `pedestal_scene.bary.json`: **`11,412 B`** (`11.14 KB`)<br>• `pedestal_scene.glb`: **`67,152 B`** (`65.58 KB`)<br>• `pedestal_showcase.html`: **`20,408 B`** (`19.93 KB`, `< 40 KB` budget OK) |
| **Total End-to-End Wall Time** | **`980.80 ms` (`0.981 s`)** |

---

## Same-Machine A/B Benchmarks vs Official Blender 5.3.1 Cycles (Apple M1 Metal GPU)

All benchmarks execute on the **exact same Apple M1 (8-core Metal GPU)** using identical `.glb` geometry, identical camera pose/FOV/DOF, physically equivalent area lights & materials, identical `1280×720` resolution and SPP, both with **AgX Punchy** color management and native GPU denoising (Blender Cycles warm steady-state timings exclude cold Metal shader compilation). See full report in [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md).

| Benchmark Scene (`1280×720` · Identical `.glb`) | SPP & Lights | **Blender 5.3.1 Cycles (M1 Metal)** | **Bary Studio Cinema Engine (M1 Metal)** | **Measured Speedup** |
| :--- | :--- | ---: | ---: | ---: |
| **Case A · Luxury Perfume Studio** | 96 SPP · 4 Area Softboxes | `41.82s` *(cold 188.34s)* | **`16.16s`** | **2.59× Faster** |
| **Case B · Sunlit Minimalist ArchViz** | 96 SPP · Nishita Sky + Volumetrics + SSS | `92.43s` | **`27.69s`** | **3.34× Faster** |
| **Case C · 32-Neon Rainy Cyberpunk Alley** | 64 SPP · **32 Area Lights** + Volumetrics | `46.45s` | **`13.04s`** | **3.56× Faster** |
| **Case C · 60-Frame 30fps Path-Traced Video** | 24 SPP/frame · **32 Area Lights** | `18.56s / frame` *(18.6 min)* | **`4.97s / frame`** *(4.99 min)* | **3.73× Faster** |

### Visual Side-by-Side Comparison

![Case A: Blender 5.3.1 Cycles vs Bary Studio Cinema — Luxury Perfume Studio](./docs/assets/ab_case_a_perfume.png)

![Case B: Blender 5.3.1 Cycles vs Bary Studio Cinema — Sunlit Minimalist ArchViz](./docs/assets/ab_case_b_archviz.png)

![Case C: Blender 5.3.1 Cycles vs Bary Studio Cinema — 32-Neon Rainy Cyberpunk Alley](./docs/assets/ab_case_c_cyberpunk.png)

### Native 6-Channel AOV Output & AI Director Control

![Bary Studio Cinema Engine — 6-Channel Pixel-Aligned AOV Contact Sheet](./docs/assets/aov_ai_director_sheet.png)

| Real-Time Metal Path-Traced Workbench | Visual Geometry Nodes Editor | Rigid-Body & XPBD Cloth + LBS Rigging |
| :---: | :---: | :---: |
| ![Bary Studio Workbench PathTrace](./docs/assets/preview_workbench_pathtrace.png) | ![Bary Studio Geometry Nodes](./docs/assets/preview_workbench_geonodes.png) | ![Bary Studio Physics and Rigging](./docs/assets/preview_physics_rig_cloth.png) |

---

## Core Capabilities

1. **Cinema GPU Compute Path Tracer (`wgpu` WGSL Compute)**:
   - Principled BSDF v2 (GGX specular, dielectric glass refraction & RGB spectral dispersion with TIR guard, Beer-Lambert absorption, clearcoat, sheen, subsurface scattering, procedural 3D micro-bump).
   - Power-weighted Light CDF + RIS multi-light resampling + NEE/MIS, physical Area Lights, Nishita physical sky + HDRI IBL, heterogeneous volumetric fog/god rays, physical DOF lens optics.
   - IEEE-754 NaN/Inf-sanitized **SVGF temporal + variance-guided À-Trous denoiser**, bounce-aware indirect firefly clamping, physical HDR Bloom, and **AgX Punchy** filmic tonemapping.
2. **Hardened 3D Geometry, Simulation & Industrial I/O**:
   - Real-time 4× MSAA PBR viewport, non-manifold-safe Half-Edge topological modeling, f64 coplanar-hardened exact CSG Booleans, Rayon multi-core sculpting, visual DAG Geometry Nodes & procedural PBR Shader Nodes, keyframe animation timeline, LBS skeletal rigging, NaN-hardened rigid-body & XPBD cloth physics.
   - Lossless cross-repo **`BarySceneIR v1` (`bary.scene.v1`)**, single-file `< 40 KB` **Bary Web HTML**, negative-scale-safe **glTF 2.0 (`.glb`/`.gltf`)** with sparse accessors & KHR extensions, concave-ear-clipped **Pixar OpenUSD (`.usda`)** & **Wavefront (`.obj`)**, and `.barys` project snapshots.
3. **AI-Native Architecture (72 Deterministic MCP Tools)**:
   - **Headless-First** + **Single Command Bus**: zero fragile `bpy.context` scripts; explicit stable `EntityId` / `MaterialId` / `LightId` / `CameraId`; atomic `scene_batch` transactions with `dry_run`, rollback, hierarchy cycle guard, finite-transform guard, and bounded Undo/Redo history depth (`DEFAULT_MAX_HISTORY_DEPTH = 200`).
   - Built-in 3D spatial reasoning (bounding boxes, MTV penetration vectors, floating drop deltas, relative placement), 2×2 quad-view & 6-channel AOV visual feedback, `ai_audit_scene`, and one-shot transactional `ai_autofix_scene`.
   - Dual-mode MCP: headless GPU (`bary-studio mcp --stdio`) or live desktop bridge (`bary-studio mcp --stdio --connect http://127.0.0.1:3721/mcp`).

---

## Architecture (8-Crate Acyclic Rust Workspace)

See [`ARCHITECTURE.md`](./ARCHITECTURE.md) for the complete dependency graph, safety invariants, and Three-Layer Open-Core governance boundary.

```text
bary-math     -> SIMD vectors/matrices/quaternions, finite/TRS guards, AABB, Ray, wgpu [0,1] projections (6 tests)
bary-geo      -> Primitives, SAH BVH2, HalfEdgeMesh, f64 CSG Boolean, Rayon sculpting, GeoNodeGraph, Rigid/XPBD physics (30 tests)
bary-scene    -> Stable-ID cycle-safe Scene graph, Principled BSDF v2 + AlphaMode, Lights/Camera, Animation & LBS Rig (6 tests)
bary-command  -> Deterministic Single Command Bus, atomic batch + dry_run, bounded Undo/Redo, checkpoints, .barys I/O (10 tests)
bary-io       -> BarySceneIR v1 (bary.scene.v1), <40 KB Bary Web HTML, glTF 2.0 (.glb/.gltf), OpenUSD (.usda), OBJ (23 tests)
bary-render   -> wgpu 4x MSAA PBR viewport, gizmos, quad-view, NaN-free WGSL Compute Path Tracer, SVGF + A-Trous, AgX (12 tests)
bary-mcp      -> Spec-compliant JSON-RPC 2.0 MCP Server (stdio + HTTP), 72 structured tools, ai_audit_scene & ai_autofix_scene (16 tests)
bary-app      -> winit + egui_dock desktop workbench (18.86 MiB release binary), embedded MCP HTTP server & headless CLI
```

---

## Quick Start

### 1. Build Release Binary
```bash
cargo build --release --bin bary-studio
```

### 2. Launch Native Desktop Workbench (with Live MCP Server)
```bash
./target/release/bary-studio --mcp-port 3721
```
- **Viewport Controls**: Right/Middle/Alt+Left orbit, Shift+Middle/Right pan, scroll zoom, Left click BVH pick & 3D Gizmo drag.
- **Blender-Compatible Hotkeys**: `G` Grab · `R` Rotate · `S` Scale · `Tab` Object/Edit/Sculpt · `W` Wireframe · `F` Focus · `1/3/7` Front/Right/Top · `Space` Play/Pause · `Cmd+Z` / `Cmd+Shift+Z` Undo/Redo.
- **Live GPU Path Tracing**: Toggle **`★ PathTrace`** in the top toolbar for progressive Metal/Vulkan/DX12 Compute path tracing directly inside the viewport.

### 3. Headless CLI Rendering & GPU Path Tracing
```bash
# Real-time PBR 2x2 quad-view render
./target/release/bary-studio render --output studio_quad.png --width 1280 --height 720 --quad-view

# Native GPU Compute Cinema Path Tracing (64 SPP + SVGF/A-Trous denoising)
./target/release/bary-studio pathtrace --output studio_pt.png --width 1280 --height 720 --samples 64
```

### 4. Connect AI Agents (Antigravity / Claude Desktop / Cursor)
See [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json):
- **Headless GPU Mode**: `bary-studio mcp --stdio`
- **Live Desktop Bridge Mode**: start `bary-studio --mcp-port 3721`, then connect with `bary-studio mcp --stdio --connect http://127.0.0.1:3721/mcp`.

---

## Verification, Examples & Reproducing Benchmarks

```bash
# Strict zero-warning Clippy check across all 8 crates, examples & tests
cargo clippy --workspace --all-targets -- -D warnings

# Run all 103 workspace tests (including live Metal GPU & WGSL Naga validation)
cargo test --workspace

# Run reproducible 30-second end-to-end killer demo (< 1s on Apple M1 Metal)
cargo run --release --example killer_demo_30s

# Run AI Cinema Director MCP example (headless GPU workflow + 6-channel AOVs)
python3 examples/03_ai_cinema_director_mcp.py

# Reproduce all 3 Cinema Engine benchmarks vs Blender Cycles (Case A/B/C + 60-frame 30fps video)
cargo run --release -p bary-app --example cinema_benchmarks -- all
blender --background --python benchmarks/render_blender_cycles.py -- all 6
python3 benchmarks/make_ab_showcase.py
```

---

## License & Open-Core Governance

Bary Studio uses a **Three-Layer Open-Core & Dual-License** model (see [`ARCHITECTURE.md`](./ARCHITECTURE.md)):
- **Open-Core Engine & Standards** (`bary-math`, `bary-geo`, `bary-scene`, `bary-command`, `bary-io`, `bary-mcp`): Dual-licensed under permissive **[MIT](./LICENSE) OR Apache-2.0**.
- **Commercial / OEM Licensing & Enterprise Extensions**: See [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md).
