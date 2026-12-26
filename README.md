# Bary `v2.4.0`

**Starts at `898 KiB` (`bary-lite` Zero-GPU CAD + CPU Path Tracer) · `3.82 MiB` Standalone GPU Path Tracer (`bary`) · `53 MiB` Cycles-Class Neural-Denoised Cinema Pro (`bary-pro`, `< 100 MB`). Headless-first: AI authors, humans review in [`bary-web`](https://github.com/bary-lab/bary-web).**

*One pure-Rust codebase. Zero Python, zero desktop GUI bloat, zero 1.3 GB runtime. Pick the exact tier for your workflow: beat `bob` (~1.1 MB) & `sculta` (~1.2–1.7 MB) in **both** binary footprint (`898 KiB`) and built-in path-traced output with `bary-lite`, run zero-dependency Metal/Vulkan/DX12 ReSTIR DI + Unified TLAS/BLAS + Adaptive Sampling in `3.82 MiB` with `bary`, or match/beat Blender 5.3.1 Cycles directly on official Blender demo scenes (`BMW27`: **`SSIM 0.9716` · `PSNR 30.79 dB` · `6.54 s` vs `7.65 s`**) in a self-contained `53 MiB` bundle with `bary-pro`.*

[简体中文](./README.zh-CN.md) · [Evolution v0.1 → v2.4](./docs/EVOLUTION_v0.1_to_v2.4.md) · [Release Notes v2.4.0](./docs/RELEASE_NOTES_v2.4.0.md) · [Benchmark Report](./benchmarks/BENCHMARK_REPORT.md) · [Architecture & Governance](./ARCHITECTURE.md) · [Changelog](./CHANGELOG.md) · [Licensing](./LICENSE-COMMERCIAL.md)

---

## Live Sci-Fi Animated Showcases *(Rendered 100% Pure-Native with `bary-pro` · `0.55–0.73 s/frame` on Apple M5 Metal)*

| **AURELIA-IX** · Precision Mechanical Cyber-Fish (`bary-pro`) | **VALKYRIE-07** · Cyberpunk Recon Mecha (`bary-pro`) |
| :---: | :---: |
| ![AURELIA-IX Mechanical Cyber-Fish animated WebP rendered with bary-pro](./docs/assets/v24_cyber_fish_pro.webp) | ![VALKYRIE-07 Cyberpunk Recon Mecha animated WebP rendered with bary-pro](./docs/assets/v24_cyber_mech_pro.webp) |
| *131 articulated CAD parts · 70.5k tris built in `171 ms` · 36 seamless frames (`720×405 @ 36 SPP + OIDN 2.5.1`) in **`26.4 s` (`0.73 s/frame`)** · `700 KiB` WebP ([script](./examples/scifi_cyber_fish.py))* | *100 articulated CAD parts · 67.7k tris built in `114 ms` · 36 seamless frames (`720×405 @ 36 SPP + OIDN 2.5.1`) in **`21.7 s` (`0.60 s/frame`)** · `805 KiB` WebP ([script](./examples/scifi_cyber_mech.py))* |

### Live Tracking Comparison: `bary-pro` (Left, `0.55 s/frame`) vs Blender 5.3.1 Cycles (Right)

![Rainy Neon Hypercar Tracking Comparison: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/v24_hypercar_vs_blender.webp)

*30 camera- & wheel-synced tracking frames (`1280×360` side-by-side, `32 SPP` + Intel OIDN 2.5.1, silky wet-asphalt reflections & Fresnel-driven automotive clearcoat): `bary-pro` renders all 30 frames in **`16.6 s` (`0.55 s/frame`)** ([script](./examples/compose_hypercar_comparison_webp.py)).*

---

## 3-Tier Native Binary Architecture (Verified on macOS arm64, `fat LTO + strip`)

| Tier | Measured Footprint | GPU Required? | What's Included | Ideal For |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** *(Ultra-Light)* | **`898 KiB`** (`919,632 B`) | **No (Pure CPU)** | **Sub-1MB** single binary (lighter than `bob` ~1.1 MB & `sculta` ~1.2–1.7 MB) · Full Parametric CAD + `f64` CSG + Half-Edge + Triangle-BVH `verify-3d` + `Bary-Pipe` DSL + **Multi-Core SAH-BVH2 CPU Path Tracer** (Tent AA, multi-sample aux normals, GGX, glass refraction, 3-pass À-Trous denoiser, Blender 5.3.1 AgX) + **ISO STEP AP214** / STL / 3MF / GLB / OBJ / 4-View SVG + Slim 5-Tool MCP | Containers, CI/CD, SSH servers, 3D printing, CAD/CAM (`STEP`), ultra-light AI agents |
| **`bary`** *(Standard, default)* | **`3.82 MiB`** (`4,002,672 B`) | **Metal / Vulkan / DX12** *(lazy init + CPU fallback)* | Zero external runtime dependencies · Full 78-tool MCP + Slim 5-tool default + **WGSL Compute GPU Path Tracer** (8-Bin SAH TLAS + Unified Single-Loop TLAS/BLAS, O(1) Walker-Vose Alias Table, **Variance-Guided Adaptive Sampling**, **Unbiased Spatiotemporal ReSTIR DI**, Equi-Angular Volumetric Fog, 64×32 Sky 2D CDF MIS, **5×5 B3-Spline SVGF**, 25-stop **Blender 5.3.1 OCIO AgX**, Float32 OpenEXR / `.npy` 6-AOVs, OpenUSD, `.barys` v3, `< 40 KB` Web HTML) | **Claude Code, Cursor, Codex, Antigravity**, AI world-model datasets, headless render farms |
| **`bary-pro`** *(Cinema Pro)* | **`53.05 MiB`** *(self-contained `< 100 MB`)* | **Metal / Vulkan / DX12** | Everything in `bary` **+ Bundled Apache-2.0 Intel OpenImageDenoise 2.5.1** neural denoiser (`cleanAux = true` on Tent-AA multi-sample HDR Beauty + Albedo + Normal AOVs, batched GPU readback, `--oidn` default / `--svgf` switchable) | Direct **Blender Cycles parity & 1.2×–2.9× speed wins** on official demo scenes & sci-fi animations without a 1.3 GB DCC install |
| *Blender 5.3.1 (reference)* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *Full desktop DCC (~24× larger than `bary-pro`, ~340× larger than `bary`, ~1,480× larger than `bary-lite`)* | *Traditional desktop DCC* |

---

## 10-Second Quick Start

### Install Prebuilt Binaries (macOS Apple Silicon & Linux x86_64)

```bash
# Default: install bary (~3.82 MiB zero-dependency GPU Cinema Path Tracer + Slim MCP)
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# Or pick the exact tier for your workflow:
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite   # 898 KiB pure-CPU CAD + CPU Path Tracer + STEP
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro    # 53 MiB self-contained Cinema Pro + Apache-2.0 OIDN 2.5
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all    # Install all 3 tiers
```

### Connect to Claude Code / Cursor / Antigravity in 1 Line

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
# Or ultra-light 898 KiB pure-CPU tier:
claude mcp add bary-lite -- ~/.local/bin/bary-lite mcp
```

*(Default Slim MCP advertises 5 compact tools (`< 2 KB` / `< 720` tokens); pass `--full-tools` to `bary`/`bary-pro` to advertise all 78 tools. See [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json).)*

---

## `Bary-Pipe`: Declarative 1-Command 3D, CAD & Cinema DSL

Run the **exact same `.bary` pipe script** across all three tiers (`bary-lite`, `bary`, `bary-pro`) or via the **`bary_run`** MCP tool:

```bash
# 898 KiB bary-lite: Zero-GPU Multi-Core CPU Path Tracer + ISO STEP AP214 / STL / 3MF / SVG Blueprint!
bary-lite render examples/showcase_chronometer.bary -o chronometer_cpu.png --w 960 --h 540 --spp 32
bary-lite export examples/cad_bracket.bary -o servo_flange.step

# 3.82 MiB bary / 53 MiB bary-pro: Metal/Vulkan/DX12 GPU Cinema Path Tracer + ReSTIR DI + OIDN
bary-pro run -f examples/showcase_chronometer.bary
```

```text
clear()
$plinth = bevel_box(2.5, 0.24, 1.9, r=0.025) | ground() | mat("nero_marble", rough=0.14)
$cradle = bevel_box(1.2, 0.14, 1.2, r=0.02) | cut(cyl(r=0.45, h=0.26)) | place(on="$plinth.top") | mat("brushed_titanium")
$bezel  = lathe(profile=[[0.45,0],[0.54,0],[0.58,0.04],[0.58,0.18],[0.54,0.22],[0.46,0.22],[0.45,0.18],[0.45,0]], flutes=72, amp=0.008, cap=false) | place(on="$cradle.top") | mat("rose_gold")
$gear   = gear(teeth=40, r=0.40, thick=0.05, spokes=5) | place(on="$cradle.top", dy=0.02) | mat("brushed_gold")
$spring = spring(turns=5.0, r0=0.065, r1=0.23, wire=0.01) | place(on="$gear.top", gap=0.012) | mat("blued_steel")
env("luxury_studio", exp=0.40); cam(pos=[-1.45, 1.72, 1.98], target=[0, 0.40, 0.04], fov=34)
export("chronometer.step"); export("chronometer.stl"); export("chronometer.3mf"); export("chronometer_blueprint.svg")
render("chronometer_hero.png", w=1280, h=720, spp=96)
```

### `bary-lite` (`898 KiB` Sub-1MB Binary) — Built-in Multi-Core CPU Path Tracer Showcase

![bary-lite 898 KiB Multi-Core CPU Path Tracer: Chronometer (Left) & CNC Servo Bracket (Right)](./docs/assets/v3_bary_lite_cpu_pt.png)

*Left: `showcase_chronometer.bary` (`38.6k` tris, `960×540 @ 32 SPP` pure CPU — Tent AA, multi-sample normals, soft shadows, rose-gold reflections, marble veining, sapphire refraction, Blender 5.3.1 AgX). Right: `cad_bracket.bary` (`7.8k` tris pure CPU + ISO-10303-21 `.step` export).*

---

## Same-Machine A/B Benchmarks vs Blender 5.3.1 Cycles (Apple M5 Metal GPU)

All benchmarks run on the **exact same Apple M5 (10-Core Metal GPU, macOS arm64)** at `1280×720`, identical geometry, camera pose/FOV, and Blender 5.3.1 calibrated **AgX Punchy** color management. See [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md) for full methodology and metrics.

### Official Blender Demo & Cinema Benchmarks (`1280×720 @ 96 SPP`)

| Benchmark Scene | Triangles & Key Optics | **Blender 5.3.1 Cycles (`~1.3 GB`)** | **`bary` (`3.82 MiB`, 5×5 SVGF)** | **`bary-pro` (`53 MiB`, OIDN 2.5)** | **Verified `v2.3.x` Result** |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **Official Blender `BMW27`** *(Mike Pan)* | **699,578 tris** · Energy-conserving clearcoat, headlamps, glossy studio | `7.65 s` (`hf 0.00154`, import `670 ms`) | **`6.28 s`** (`hf 0.00035`, `PSNR 29.06 dB`, `SSIM 0.9308`) | **`6.54 s`** (`hf 0.00042`, **`PSNR 30.79 dB`**, **`SSIM 0.9716`**, import `138 ms`) | **1.17×–1.22× faster** · **3.67× cleaner** · **4.8× faster import** · sharper 4× headlight & spoke crops |
| **Golden-Hour Glass Poolside Villa** | 109 entities · Exact 1:1 Nishita azimuth + glass + capillary water | `22.36 s` (`hf 0.00195`) | **`9.95 s`** | **`10.20 s`** (`hf 0.00147`, **`PSNR 19.96 dB`**, **`SSIM 0.7924`**) | **2.19× faster** · **`+4.59 dB` PSNR / `+0.15` SSIM leap** · 1:1 matched sun shadows & capillary pool |
| **Rainy Neon Hypercar Tunnel** | Equi-Angular fog + 32 neon lights + silky wet asphalt + Fresnel clearcoat | `16.98 s` (`hf 0.00154`) | **`5.65 s`** | **`5.91 s`** (`hf 0.00063`, **`PSNR 19.69 dB`**, **`SSIM 0.8149`**) | **2.87× faster** · **2.44× cleaner** · **`+2.35 dB` PSNR** · zero tarmac gravel speckles |
| **Swiss Flying Tourbillon** *(v2 baseline)* | 66k tris · Dispersive sapphire + 5-level SVGF | `8.98 s` (`hf 0.00196`) | **`3.15 s`** (`hf 0.00133`) | — | **2.85× faster** · **1.47× cleaner** |
| **60-Frame 30fps Videos** *(SVGF Temporal)* | Tourbillon / Rainy Hypercar (`1280×720`) | `129.5 s` / `194.9 s` | **`26.9 s` / `32.4 s`** | **`0.55 s/frame`** *(Hypercar 640×360 OIDN)* | **4.81×–6.02× faster** · lower temporal flicker |

### Side-by-Side Visual Verification (`bary-pro` Left vs Blender 5.3.1 Cycles Right)

![Official Blender BMW27 (699,578 tris): Bary Pro 53 MiB (Left, 6.54s, SSIM 0.9716) vs Blender 5.3.1 Cycles (Right, 7.65s) with 4x Headlight & Rim Crops](./docs/assets/v3_bmw27_pro_vs_blender.png)

![Golden-Hour Glass Villa Poolside: Bary Pro (Left, 10.20s, exact Nishita sun & capillary water) vs Blender 5.3.1 Cycles (Right, 22.36s)](./docs/assets/v3_villa_pro_vs_blender.png)

![Rainy Neon Hypercar Tunnel: Bary Pro (Left, 5.91s, silky wet asphalt & clearcoat) vs Blender 5.3.1 Cycles (Right, 16.98s)](./docs/assets/v3_hypercar_pro_vs_blender.png)

![Tourbillon 3-Way Evolution: v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_tourbillon.png)

---

## Core Technical Highlights

1. **Cinema GPU Compute Path Tracer (`wgpu` WGSL Compute)**:
   - **High-Occupancy Metal/Vulkan/DX12 Ray Tracing**: 8-Bin SAH 1-instance-leaf TLAS + **Unified Single-Loop Stack TLAS+BLAS** traversal, **O(1) Walker-Vose Alias Table** light sampling packed with zero extra bytes, hoisted per-instance opaque shadow fast-exit, and **Zero-Extra-Buffer Variance-Guided Adaptive Sampling** (`32 SPP` warmup, edge/normal-coherence guarded).
   - **Unbiased Spatiotemporal ReSTIR DI & Blender 5.3.1 Optics**: GRIS pairwise-MIS spatial & temporal ReSTIR DI, Tent AA + multi-sample auxiliary normals, Fresnel-driven energy-conserving automotive Clearcoat, 1:1 Blender Nishita sky azimuth & Mie horizon glow, capillary `WaterRipples`, silky `WetAsphalt`, Kulla-Fajardo Equi-Angular volumetric fog, 64×32 Sky 2D CDF MIS, and 25-stop **Blender 5.3.1 OCIO AgX**.
   - **Dual Denoiser Architecture**: Zero-dependency **5×5 B3-Spline SVGF + Temporal Reprojection** in `bary` (`3.82 MiB`), and **Apache-2.0 Intel OpenImageDenoise 2.5.1** (`cleanAux = true`, batched 3-AOV readback) in `bary-pro` (`53.05 MiB` portable bundle).
   - **2D PBR Textures & Float32 AOVs**: Spec-compliant linear/sRGB glTF 2.0 4-slot PBR textures (`AlphaMode::Mask`/`Blend`), zero-dep IEEE-754 Float32 **OpenEXR (`.exr`) + NumPy (`.npy`)** 6-AOV export.
2. **Sub-1MB Zero-GPU Pure-Rust CAD + CPU Path Tracer (`bary-lite`, `898 KiB`)**:
   - **Multi-Core SAH-BVH2 CPU Path Tracer (`std::thread::scope`)**: Tent AA, multi-sample aux normals, GGX Principled BSDF, glass refraction + Beer-Lambert, soft area lights, procedural marble/sky, 3-pass 5×5 À-Trous denoiser, and Blender 5.3.1 AgX Punchy — all inside an `898 KiB` zero-GPU executable.
   - **Industrial CAD & Manufacturing I/O**: Read-only BSP `f64` CSG engine, Half-Edge bevel/shell/extrude/inset/mirror, 5 mechanical generators (`Lathe`, `SplineLoft`, `InvoluteGear`, `HelicalSpring`, `FacetedBlade`), **ISO-10303-21 STEP AP214 (`.step`/`.stp`)**, watertight Binary/ASCII **STL**, **3MF**, **4-View Dimensioned SVG Blueprints**, **GLB**, and **OBJ**.
3. **AI-Native Engine Architecture (Slim 5-Tool Default / 78 Full MCP Tools + `Bary-Pipe`)**:
   - Multi-session HTTP `SessionPool` (`Mcp-Session-Id`), atomic `scene_batch` with `$alias` bindings & rollback, Copy-on-Write bounded Undo/Redo, binary `.barys` v3 (`53×` faster saves), and triangle-BVH `verify-3d` audit + `ai_autofix_scene`.

---

## 7-Crate Acyclic Rust Workspace (0 Warnings)

```text
bary-math     -> SIMD vectors/matrices/quaternions, finite/TRS guards, AABB, Ray, wgpu [0,1] projections
bary-geo      -> Primitives, 5 industrial CAD generators, 12-Bin SAH BVH2, HalfEdgeMesh, f64 CSG, sculpt, GeoNodes, physics
bary-scene    -> Stable-ID cycle-safe Scene graph, Principled BSDF v2 + 2D PBR textures + procedural materials, Animation & Rig
bary-command  -> Single Command Bus, CoW snapshot pool, $alias atomic batching, bounded Undo/Redo, .barys v3 I/O
bary-io       -> STEP AP214, STL, 3MF, 4-View SVG, Multi-Core CPU Path Tracer, Pure-Rust PNG, glTF 2.0, OpenUSD, OBJ, OpenEXR/NPY, BarySceneIR v1, Web HTML
bary-render   -> wgpu 4x MSAA PBR viewport, WGSL Compute Cinema Path Tracer (Unified TLAS+BLAS + ReSTIR DI + Adaptive Sampling + 5x5 SVGF + AgX), optional Apache-2.0 OIDN 2.x loader
bary-mcp      -> JSON-RPC 2.0 MCP Server (Slim 5-tool default / 78 full tools), Bary-Pipe DSL, bary-lite / bary / bary-pro binaries
```

---

## Building From Source & Verification

```bash
# Build all 3 optimized release tiers (0 warnings)
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --bin bary
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --features pro --bin bary-pro

# Package self-contained < 100 MB bary-pro bundle (bundles Apache-2.0 OIDN dylibs with @loader_path)
./scripts/package_pro.sh

# Run full test suites across all 3 tiers (0 warnings)
RUSTFLAGS="-D warnings" cargo test -p bary-mcp --no-default-features
RUSTFLAGS="-D warnings" cargo test --workspace
RUSTFLAGS="-D warnings" cargo test -p bary-render --features oidn
```

---

## License

Everything in this repository is dual-licensed under **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** — all crates, including the `bary-render` GPU path tracer and `bary-pro` Intel OpenImageDenoise (Apache-2.0) integration. No copyleft, no CLA, no feature gating in the open crates. See [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md) for optional hosted services built on top of the open engine.
