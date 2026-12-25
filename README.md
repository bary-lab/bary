# Bary Studio `v2.0 Cinema Engine`

**AI-native, pure-Rust 3D creation engine & desktop workbench built on `wgpu` (Apple Metal / Vulkan / DX12) and `egui_dock` — featuring a Cinema GPU Compute Path Tracer (`2.6×–3.7×` faster than Blender 5.3.1 Cycles on Apple M1 Metal), 68 deterministic MCP tools, multi-channel AOVs, and 1:1 WebGPU export to [Bary](https://github.com/bary-lab/bary).**

> **Part of the [Bary Lab](https://github.com/bary-lab) Ecosystem** — Create with AI in **Bary Studio**, ship to the Web in 67 KB with [**Bary**](https://github.com/bary-lab/bary).

---

## Same-Machine A/B Benchmarks vs Official Blender 5.3.1 Cycles (Apple M1 Metal GPU)

All benchmarks execute on the **exact same Apple M1 (8-core Metal GPU)** using identical `.glb` geometry, identical camera pose/FOV/DOF, physically equivalent area lights & materials, identical `1280×720` resolution and SPP, both with **AgX Punchy** color management and native GPU denoising (Blender Cycles warm steady-state timings exclude cold Metal shader compilation). See full report in [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md).

| Benchmark Scene (`1280×720` · Identical `.glb`) | SPP & Lights | **Blender 5.3.1 Cycles (M1 Metal)** | **Bary Studio v2.0 Cinema (M1 Metal)** | **Measured Speedup** |
| :--- | :--- | ---: | ---: | ---: |
| **Case A · Luxury Perfume Studio** | 96 SPP · 4 Area Softboxes | `41.82s` *(cold 188.34s)* | **`16.16s`** | **2.59× Faster** |
| **Case B · Sunlit Minimalist ArchViz** | 96 SPP · Nishita Sky + Volumetrics + SSS | `92.43s` | **`27.69s`** | **3.34× Faster** |
| **Case C · 32-Neon Rainy Cyberpunk Alley** | 64 SPP · **32 Area Lights** + Volumetrics | `46.45s` | **`13.04s`** | **3.56× Faster** |
| **Case C · 60-Frame 30fps Path-Traced Video** | 24 SPP/frame · **32 Area Lights** | `18.56s / frame` *(18.6 min)* | **`4.97s / frame`** *(4.99 min)* | **3.73× Faster** |

### Visual Side-by-Side Comparison

![Case A: Blender 5.3.1 Cycles vs Bary Studio v2.0 Cinema — Luxury Perfume Studio](./docs/assets/ab_case_a_perfume.png)

![Case B: Blender 5.3.1 Cycles vs Bary Studio v2.0 Cinema — Sunlit Minimalist ArchViz](./docs/assets/ab_case_b_archviz.png)

![Case C: Blender 5.3.1 Cycles vs Bary Studio v2.0 Cinema — 32-Neon Rainy Cyberpunk Alley](./docs/assets/ab_case_c_cyberpunk.png)

### Native 6-Channel AOV Output & AI Director Control

![Bary Studio v2.0 Cinema Engine — 6-Channel Pixel-Aligned AOV Contact Sheet](./docs/assets/aov_ai_director_sheet.png)

| Real-Time Metal Path-Traced Workbench | Visual Geometry Nodes Editor | Rigid-Body & XPBD Cloth + LBS Rigging |
| :---: | :---: | :---: |
| ![Bary Studio Workbench PathTrace](./docs/assets/preview_workbench_pathtrace.png) | ![Bary Studio Geometry Nodes](./docs/assets/preview_workbench_geonodes.png) | ![Bary Studio Physics and Rigging](./docs/assets/preview_physics_rig_cloth.png) |

---

## Core Capabilities

1. **Cinema GPU Compute Path Tracer (`wgpu` WGSL Compute)**:
   - Principled BSDF v2 (GGX specular, dielectric glass refraction & RGB spectral dispersion, Beer-Lambert absorption, clearcoat, sheen, subsurface scattering, procedural 3D micro-bump).
   - Power-weighted Light CDF + RIS multi-light resampling + NEE/MIS, physical Area Lights, Nishita physical sky + HDRI IBL, heterogeneous volumetric fog/god rays, physical DOF lens optics.
   - Albedo-demodulated **SVGF temporal + variance-guided À-Trous denoiser**, physical HDR Bloom, and **AgX Punchy** filmic tonemapping.
2. **Full 3D Creation & Simulation Stack**:
   - Real-time 4× MSAA PBR viewport, Half-Edge topological modeling, exact CSG Booleans, Rayon multi-core million-vertex sculpting, visual DAG Geometry Nodes & procedural PBR Shader Nodes, keyframe animation timeline, LBS skeletal rigging, rigid-body & XPBD cloth physics.
   - Native industrial I/O: **glTF 2.0 (`.glb`/`.gltf`)**, **Pixar OpenUSD (`.usda`)**, **Wavefront (`.obj`)**, and deterministic **`.barys`** project snapshots.
3. **AI-Native Architecture (68 Deterministic MCP Tools)**:
   - **Headless-First** + **Single Command Bus**: zero fragile `bpy.context` scripts; explicit stable `EntityId` / `MaterialId` / `LightId` / `CameraId`; atomic `scene_batch` transactions with `dry_run` pre-flight validation, automatic rollback, and single-step Undo.
   - Built-in 3D spatial reasoning (bounding boxes, overlap/floating prevention, relative placement), 2×2 quad-view & 6-channel AOV visual feedback, and autonomous `ai_audit_scene` quality checks.
   - Dual-mode MCP: headless GPU (`bary-studio mcp --stdio`) or live desktop bridge (`bary-studio mcp --stdio --connect http://127.0.0.1:3721/mcp`) driving the native viewport in real time.

---

## Architecture (8-Crate Acyclic Rust Workspace)

```text
bary-math     -> SIMD vectors/matrices/quaternions, TRS, AABB, Ray, wgpu [0,1] projections
bary-geo      -> Primitives, SAH BVH2, HalfEdgeMesh, CSG Boolean, Rayon sculpting, GeoNodeGraph, Rigid/XPBD physics, procedural cinema assets
bary-scene    -> Stable-ID Scene graph, Principled BSDF v2 & ShaderNodeGraph baking, Lights/Camera, Animation & SkeletonRig (LBS)
bary-command  -> Deterministic Single Command Bus, atomic batch + dry_run, Undo/Redo, checkpoints, .barys persistence
bary-io       -> Bidirectional glTF 2.0 (.glb/.gltf), Wavefront (.obj), Pixar OpenUSD (.usda)
bary-render   -> wgpu 4x MSAA PBR viewport, shadows, gizmos, quad-view, WGSL Compute Cinema Path Tracer, SVGF + A-Trous denoiser, AgX Bloom
bary-mcp      -> Native JSON-RPC 2.0 MCP Server (stdio + Streamable HTTP/SSE), 68 structured tools, AI scene auditing
bary-app      -> winit + egui_dock desktop workbench (bary-studio binary), live embedded MCP HTTP server & headless render CLI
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

## Examples & Reproducing Benchmarks

```bash
# Run full Rust workspace test suite
cargo test --workspace

# Run AI Cinema Director MCP example (68-tool headless GPU workflow + 6-channel AOVs)
python3 examples/03_ai_cinema_director_mcp.py

# Run all 3 Cinema Engine benchmarks (Case A/B/C + 60-frame 30fps video)
cargo run --release -p bary-app --example cinema_benchmarks -- all

# Compare against local Blender Cycles on identical exported .glb scenes
blender --background --python benchmarks/render_blender_cycles.py -- all 6
python3 benchmarks/make_ab_showcase.py
```

## License

Dual-licensed under [MIT](./LICENSE) OR Apache-2.0.
