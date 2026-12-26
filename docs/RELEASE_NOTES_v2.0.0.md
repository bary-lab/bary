# Bary Studio `v2.0.0` Release Notes

**Release Date**: 2026-12-26  
**Workspace Version**: `2.0.0` (all 8 acyclic Rust crates synchronized)  
**Target Architecture**: Pure Rust (Edition 2024, `rustc 1.101.0`) · `wgpu 30` (Metal / Vulkan / DX12) · Zero-GPU CPU Mode · `egui_dock` · JSON-RPC 2.0 MCP  

---

## 1. Executive Summary

**Bary Studio `v2.0.0`** delivers a generational leap across **binary footprint**, **AI workflow ergonomics**, **physical optics & GPU throughput**, and **industrial 3D-printing / CAD manufacturing**:

1. **3-Tier Ultra-Light Modular Binaries** (`fat LTO + strip + panic = "abort"`):
   - **`bary-lite` (`2.18 MiB`)**: Pure-CPU zero-GPU headless CAD, `Bary-Pipe` DSL, 73 MCP tools, Binary/ASCII STL, 3MF, 4-view dimensioned SVG blueprints, GLB/OBJ/OpenUSD/HTML, and a pure-Rust CPU Studio Rasterizer.
   - **`bary-mcp` (`3.74 MiB`)**: **350× smaller than Blender (`~1.3 GB`)**, yet packs the full native Metal/Vulkan/DX12 WGSL Compute Cinema Path Tracer (2D PBR textures, Principled BSDF v2, SVGF, AgX Punchy, 6-ch AOVs, 60fps video) + 73 MCP tools + `Bary-Pipe` CLI (with automatic CPU fallback when no GPU is present).
   - **`bary-studio` (`12.45 MiB`, down `-34%` from `18.86 MiB` in `v1.0.0`)**: Full native `egui_dock` Desktop 3D Workbench with live viewport path tracing, visual Geometry & Shader Nodes, physics, rigging, and HTTP MCP bridge.
2. **`Bary-Pipe` Declarative 3D/CAD/Cinema DSL (`bary_run` MCP tool #73 + `run` CLI)**:
   - Author complete CSG-machined CAD assemblies, horological gears/springs/lathes, semantic bounding-box placements (`| place(on="$base.top")`), radial/linear arrays, cinema studio lighting, multi-format 3D-print/blueprint exports, and GPU renders in one concise pipe script.
3. **8-Iteration Cinema Optics, CSG & Metal Throughput Evolution (`2×–6×` Faster than Blender 5.3.1 Cycles)**:
   - Beat Blender 5.3.1 Cycles on Apple M5 Metal across all 6 industry still benchmarks (**`1.93×–4.42×` faster**, **`1.18×–1.83×` lower denoiser noise than OIDN**) and both 60-frame 30fps cinema videos (**`4.81×–6.02×` faster**, **lower temporal flicker than Blender** on both sequences).
4. **Full 2D PBR Image Texture Pipeline, Copy-on-Write Undo Pool & `$alias` Atomic Batching**:
   - Full 4-slot 2D PBR texture atlas in WGSL Compute Path Tracer & glTF 2.0 round-trip (`albedo`, `normal`, `metallic_roughness`, `emissive` + `AlphaMode::Mask`/`Blend`), CoW snapshot pool in `bary-command`, and cross-command `$alias` referencing inside `scene_batch`.

---

## 2. Verified Release Metrics (Apple M5, macOS arm64)

### 2.1 Binary Footprint & Quality Gates

| Verification Gate | Command | Verified Result |
| :--- | :--- | :--- |
| **Zero-GPU CPU Tests** | `RUSTFLAGS="-D warnings" cargo test -p bary-mcp --no-default-features` | **17 passed, 0 failed**, 0 warnings |
| **Headless GPU Check** | `RUSTFLAGS="-D warnings" cargo check -p bary-mcp --no-default-features --features gpu --all-targets` | **Exit `0`**, 0 warnings |
| **Full Workspace Tests** | `RUSTFLAGS="-D warnings" cargo test --workspace` | **126 passed, 0 failed** (up from 103 in `v1.0.0`), live Metal GPU + 9 WGSL Naga checks |
| **`bary-lite` Binary** | `cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite` | **`2.18 MiB`** (`2,284,384` bytes) |
| **`bary-mcp` Binary** | `cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu --bin bary-mcp` | **`3.74 MiB`** (`3,919,408` bytes) |
| **`bary-studio` Binary** | `cargo build --release --bin bary-studio` | **`12.45 MiB`** (`13,056,656` bytes, `-34%` vs `v1.0.0`) |

### 2.2 End-to-End `Bary-Pipe` Benchmarks

| Showcase Script | Binary & Mode | Wall Time | Verified Outputs |
| :--- | :--- | ---: | :--- |
| `examples/cad_bracket.bary` | `bary-lite` (`2.18 MiB`, Zero-GPU CPU) | **`0.124 s`** (`124.4 ms`) | `servo_flange.stl` (`383 KB`), `.3mf` (`93 KB`), 4-view `.svg` blueprint, `.glb` (`361 KB`), `1200×800` CPU Quad-View PNG (`51.5 ms`) |
| `examples/showcase_chronometer.bary` | `bary-mcp` (`3.74 MiB`, Metal GPU 96 SPP) | **`2.96 s`** (`2.71 s` GPU render) | `38,598 tris`, `chronometer.stl`, `.3mf`, `.svg`, `.glb`, `.html`, `1280×720` 96 SPP Cinema Hero PNG |

### 2.3 Same-Machine Benchmarks vs Blender 5.3.1 Cycles (Apple M5 10-Core Metal)

| Benchmark (`1280×720`) | Blender 5.3.1 Cycles | **Bary Studio v2.0** | Result |
| :--- | ---: | ---: | :--- |
| **Tourbillon Watch (96 SPP)** | `8.98 s` (`hf 0.00196`) | **`3.15 s`** (`hf 0.00133`) | **2.85× faster** · **1.47× cleaner** |
| **Rainy Hypercar Tunnel (96 SPP)** | `16.98 s` (`hf 0.00154`) | **`3.84 s`** (`hf 0.00084`) | **4.42× faster** · **1.83× cleaner** |
| **Classic Classroom GI (96 SPP)** | `16.59 s` (`hf 0.00168`) | **`4.49 s`** (`hf 0.00142`) | **3.69× faster** · **1.18× cleaner** |
| **Pure-MCP Chronometer (96 SPP, 1.0× Watts)** | `12.22 s` (`lum 0.360`) | **`6.32 s`** (`lum 0.371`) | **1.93× faster** · **1.6% exposure match** |
| **Pure-MCP Glass Villa (96 SPP, 1:1 Nishita)** | `22.36 s` (`hf 0.00195`) | **`6.95 s`** (`hf 0.00133`) | **3.22× faster** · **1.47× cleaner** |
| **Tourbillon 60-Frame 30fps Video** | `129.48 s` (flicker `0.1296`) | **`26.94 s`** (flicker `0.0893`) | **4.81× faster** · **1.45× more stable** |
| **Rainy Hypercar 60-Frame 30fps Video** | `194.90 s` (flicker `0.0644`) | **`32.38 s`** (flicker `0.0577`) | **6.02× faster** · **More stable than Blender** |

---

## 3. Prebuilt Release Assets & Installation

Download prebuilt archives from this release or run the one-line installer:

```bash
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh
```

- `bary-lite-macos-arm64.tar.gz` — Zero-GPU pure-CPU CAD + `Bary-Pipe` + STL/3MF/SVG (`2.18 MiB` binary)
- `bary-mcp-macos-arm64.tar.gz` — Headless Metal GPU Cinema Path Tracer + 73 MCP Tools (`3.74 MiB` binary)
- `bary-studio-macos-arm64.tar.gz` — Full Native Desktop 3D Workbench (`12.45 MiB` binary)
- `SHA256SUMS.txt` — Cryptographic SHA-256 verification checksums (Linux x86_64 binaries are additionally built & attached by `.github/workflows/release.yml` on tag push)
