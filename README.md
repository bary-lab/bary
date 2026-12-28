# Bary `v2.5.67`

[![CI](https://github.com/bary-lab/bary/actions/workflows/ci.yml/badge.svg)](https://github.com/bary-lab/bary/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bary-lab/bary)](https://github.com/bary-lab/bary/releases/latest)
[![Showcase Site](https://img.shields.io/badge/site-bary--lab.github.io%2Fbary-2ee59d.svg)](https://bary-lab.github.io/bary/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](./LICENSE)

**Headless Pure-Rust 3D, CAD & GPU Path-Tracing Engine Built for AI Agents, CI/CD, and Web Pipelines.**

> **Zero Python. Zero GUI bloat. Zero 1.3 GiB runtime.** Pick the exact native binary for your environment:
> - **`bary-lite` (`849 KiB`)** — Pure-CPU multi-core path tracer + parametric CAD / `f64` CSG + DFM 3D-print audit + ISO STEP AP214 / STL / 3MF / auto-PCD SVG blueprints + Slim MCP.
> - **`bary` (`3.79 MiB`)** — Zero-dependency `wgpu` Metal/Vulkan/DX12 compute path tracer + real-time PBR viewport (ReSTIR DI, 5×5 SVGF, viewport HDRI skybox/IBL + Nishita physical sky & auto-sun + 12-mode procedural micro-surfaces + sky/glass height fog + ORM AO + focus spot shadows, glTF 2.0 skinning/morphs/ORM/`KHR_materials_pbrSpecularGlossiness`, `EXT_mesh_gpu_instancing` & full 11/11 Khronos PBR Next optics, OBJ/MTL 4-channel PBR textures, AgX, OpenUSD `PointInstancer`/`UsdUVTexture`/`DomeLight`/`timeSamples`, `BarySceneIR v1`, 6-AOV EXR/NPY) + Slim 5-tool / Full 78-tool MCP.
> - **`bary-pro` (`53 MiB`)** — Self-contained bundle adding Apache-2.0 **Intel OpenImageDenoise 2.5.1**; beats Blender 5.3.1 Cycles in render speed on **51/53 open-source scenes** (median `4.38×`, up to `14.91×`, including 8.73M-tri scenes), **10/10 animations**, and **3/3 Enterprise 4K 20-Second 6-Shot Cinema Tracks (`1.30×–2.17×` faster)**.
>
> **Explore the interactive [▶ 4K Showcase & Clay↔PBR Sliders](https://bary-lab.github.io/bary/) · Author headlessly in `bary` → ship to the browser in [`bary-web`](https://github.com/bary-lab/bary-web) ([▶ Live WebGPU Demo](https://bary-lab.github.io/bary-web/)).**

[简体中文](./README.zh-CN.md) · [**4K Enterprise 20s Cinema Trilogy**](./docs/SHOWCASE_4K_ENTERPRISE.md) · [**53-Plate & 10-Video Open-Source Gallery**](./docs/SHOWCASE_50_GALLERY.md) · [Benchmark Report](./benchmarks/BENCHMARK_REPORT.md) · [Evolution v0.1 → v2.4.47](./docs/EVOLUTION_v0.1_to_v2.4.md) · [Architecture](./ARCHITECTURE.md) · [Changelog](./CHANGELOG.md)

---

## Enterprise 4K UHD & 20-Second 6-Shot Cinema Trilogy *(3 / 3 Faster Than Blender 5.3.1 Cycles)*

> **100% Real Open-Source Assets** rendered at **Native 4K UHD (`3840×2160 @ 96 SPP`)** and **20.0s 6-Shot 4K-Wide Cinema Films (`3840×1080 @ 24 fps`, `480 frames`)** on Apple M5 Metal GPU (**Left = `bary-pro` `53 MiB` · Right = Blender 5.3.1 Cycles `1.30 GiB`**). Full 4K boards, Clay-vs-PBR splits & 4-tier matrices in [`docs/SHOWCASE_4K_ENTERPRISE.md`](./docs/SHOWCASE_4K_ENTERPRISE.md) and [**bary-lab.github.io/bary**](https://bary-lab.github.io/bary/).

| **Track A · World Landmark: Paris Eiffel Tower** (`549,159` tris · CC-BY-4.0) — **`1.30×` Faster** (`15.3×` Import · `32.04 dB` @ 4K) |
| :---: |
| ![Track A 20s 6-Shot Eiffel Tower Cinema Film: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/enterprise_4k/track_a_eiffel_20s_6shot.webp) |
| *6 cinema camera moves (water-skim dolly, under-arch vault, macro slider, vertical crane, summit orbit, aerial reveal) · `bary-pro 2.79 s/f` vs Cycles `3.63 s/f` (peak `2.44×`)* |

| **Track B · Enterprise Urban Planning: Lower Manhattan & Brooklyn Bridge** (`974,433` tris · Live OSM `ODbL`) — **`1.38×` Faster** (`22.7×` Import) |
| :---: |
| ![Track B 20s 6-Shot Lower Manhattan Drone Film: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/enterprise_4k/track_b_manhattan_20s_6shot.webp) |
| *3,605 real OSM 3D buildings/parts, 1,880 roads, 40 piers, One WTC & Brooklyn Bridge · `bary-pro 3.67 s/f` vs Cycles `5.08 s/f` (5/6 shots won, peak `2.30×`)* |

| **Track C · Commercial Product & 13-Layer Exploded CAD: Khronos Chronograph Watch** (`106,414` tris · CC-BY-4.0) — **`2.17×` Faster** |
| :---: |
| ![Track C 20s 6-Shot Luxury Watch Commercial & Exploded Film: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/enterprise_4k/track_c_watch_20s_6shot.webp) |
| *Sapphire crystal, 18K gold armor, 38.7k-tri knurled crown, Shot-5 13-layer exploded assembly · **6/6 film shots won** (`2.88 s/f` vs `6.26 s/f`) & **9/10 native 4K stills faster (up to `3.38×`)*** |

---

## Visual Verification vs Blender 5.3.1 Cycles *(10 / 10 Animations Faster on Apple M5 Metal)*

> **100% Open-Source Assets** (Khronos `glTF-Sample-Assets`, Poly Haven 2K CC0, Official Blender `.blend` demos, `SpaceshipGenerator`, and community CAD benchmarks). Side-by-side animated WebPs: **Left = `bary-pro` (`53 MiB`) · Right = Blender 5.3.1 Cycles (`~1.30 GiB`)**. See all **10 videos + 53 plates** in [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md).

| **Khronos `SciFiHelmet`** · `6.82×` Faster (`35.34 dB` / `0.9964` SSIM) | **Khronos `BrainStem` 57-Bone Mech** · `4.45×` Faster (glTF Skinning) |
| :---: | :---: |
| ![SciFiHelmet animated comparison: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/01_scifi_helmet_cyber_orbit.webp) | ![BrainStem 57-bone skeletal animated comparison: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/02_brainstem_mech_skeletal_action.webp) |
| *23.4k tris · 48 frames · `188.9 ms/f` vs Cycles `1,288.7 ms/f` (`6.82×` faster)* | *61.7k tris · 48 frames · `274.6 ms/f` vs Cycles `1,222.2 ms/f` (`4.45×` faster)* |

| **`SpaceshipGenerator` Dreadnought Titan (152k)** · `8.59×` Faster (`0.9915` SSIM) | **Khronos `DragonDispersion` Spectral Glass** · `1.41×` Faster (`0.9829` SSIM) |
| :---: | :---: |
| ![Dreadnought Titan 152k sci-fi warship flyby: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/03_dreadnought_starship_flyby.webp) | ![DragonDispersion spectral glass turntable: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/05_dragon_dispersion_crystal.webp) |
| *152.2k tris · 48 frames · `141.4 ms/f` vs Cycles `1,214.9 ms/f` (`8.59×` faster)* | *135.0k tris · 48 frames · `922.4 ms/f` vs Cycles `1,300.3 ms/f` (`1.41×` faster)* |

| **Official Blender `BMW27` (699k tris)** · `1.24×` Faster (`0.9922` SSIM) | **4-Engine Showdown: Procedural Gear Train** · `8.31×` Faster vs Cycles |
| :---: | :---: |
| ![Official BMW27 699k turntable: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/06_bmw27_official_turntable.webp) | ![4-Engine Gear Train Turntable: bob v1.3.1 vs bary-lite 849 KiB vs bary-pro vs Blender 5.3.1](./docs/assets/showcase_v24/videos/10_4engine_bob_bary_blender_gear_train.webp) |
| *699.6k tris · 48 frames · `1,162.7 ms/f` vs Cycles `1,436.7 ms/f` (`1.24×` faster)* | *`bary-lite` (`849 KiB` CPU) `13.6 ms/f` · `bary-pro` `88.0 ms/f` · `bob` `167.0 ms/f` · Cycles `731.3 ms/f`* |

---

## 10-Second Quick Start

### Install Prebuilt Binaries (SHA-256 Verified)

```bash
# macOS (Apple Silicon) & Linux (x86_64) — default installs `bary` (3.79 MiB GPU Path Tracer + Slim MCP)
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# Or pick a specific tier:
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite   # 849 KiB pure-CPU CAD + CPU Path Tracer + STEP
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro    # 53 MiB self-contained Cinema Pro + Apache-2.0 OIDN 2.5
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all    # Install all 3 tiers
```

```powershell
# Windows (x86_64 PowerShell)
irm https://raw.githubusercontent.com/bary-lab/bary/main/install.ps1 | iex
# Or install via Scoop / Homebrew:
scoop bucket add yingshuaichen https://github.com/yingshuaichen/scoop-bucket && scoop install bary bary-lite
# macOS / Linux Homebrew:
brew tap yingshuaichen/tap && brew install bary bary-lite
```

### Connect to Claude Code / Cursor / Antigravity in 1 Line

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
# Or ultra-light 849 KiB pure-CPU tier for containers & CAD/3D-printing:
claude mcp add bary-lite -- ~/.local/bin/bary-lite mcp
```

*(Default Slim MCP advertises 5 high-leverage tools in `< 720` tokens; pass `--full-tools` to `bary`/`bary-pro` to expose all 78 low-level tools. See [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json).)*

---

## 3-Tier Native Binary Architecture *(Measured macOS arm64, `fat LTO + strip`)*

| Engine / Tier | Stripped Footprint | GPU Required? | What's Included | Ideal For |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** *(Ultra-Light)* | **`848.97 KiB`** (`869,344 B`) | **No (Pure CPU)** | Sub-850 KiB single binary · Parametric CAD + Manifold-Guarded `f64` CSG + Bishop-Frame `tube()`/`pipe()` + Concave `extrude2d()` + DFM 3D-Print Critique + `Bary-Pipe` DSL + **Multi-Core `CpuTlas` SAH-BVH2 CPU Path Tracer** (GGX VNDF, KHR IOR/Specular/Charlie Sheen, Area-Light MIS, Adaptive Sampling, AgX) + **ISO STEP AP214 Multi-Part Assembly Instancing** / STL / 3MF Instanced / GLB `EXT_mesh_gpu_instancing` / OBJ / **Auto Ø Bore & PCD SVG Blueprints** + Slim 5-Tool MCP | Docker containers, CI/CD, headless SSH servers, 3D printing, CAD/CAM (`STEP`), ultra-light AI agents |
| **`bary`** *(Standard, default)* | **`3.79 MiB`** (`3,969,456 B`) | **Metal / Vulkan / DX12** *(lazy init + CPU fallback)* | Zero runtime deps · Slim 5-tool / Full 78-tool MCP + **WGSL Compute GPU Path Tracer & Real-Time PBR Viewport** (Depth-15 SAH TLAS + 48B Hot/Cold SoA + Unified Stack-36 TLAS/BLAS, Single-Pass Transparent Shadows, O(1) Walker-Vose Alias Table, **Unbiased Spatiotemporal ReSTIR DI**, M=8 Equi-Angular Fog, Viewport HDRI Skybox/IBL + 12-Mode Procedural Surfaces + Sky/Glass Height Fog + ORM AO + Focus Spot Shadows, 256×128 Sky CDF MIS, Full 11/11 Khronos PBR Next incl. Dispersion, glTF 2.0 Skinning/Morphs/ORM, **5×5 SVGF**, **Blender 5.3.1 AgX**, Float32 OpenEXR / `.npy` 6-AOVs, OpenUSD `UsdUVTexture`/`DomeLight`/`timeSamples`, `.barys` v3, `< 40 KB` Animated WebGPU HTML Showcase) | **Claude Code, Cursor, Codex, Antigravity**, AI synthetic-data pipelines, headless render farms |
| **`bary-pro`** *(Cinema Pro)* | **`53.05 MiB`** *(binary + OIDN)* | **Metal / Vulkan / DX12** | Everything in `bary` **+ Bundled Apache-2.0 Intel OpenImageDenoise 2.5.1** (resolution-cached Metal/CPU buffers, zero-copy Apple Silicon unified memory, `cleanAux` control, AA albedo/normal refinement, unclipped pre-OIDN HDR) | Cycles-class photorealism & `1.1×–14.9×` speedups on up to **8.73M-triangle** official Blender scenes & animations |
| *Blender 5.3.1 (reference)* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *Full interactive desktop DCC suite (`24.5×` larger than `bary-pro`, `354×` larger than `bary`, `1,568×` larger than `bary-lite`)* | *Interactive GUI modeling, sculpting, rigging & compositing* |

---

## `Bary-Pipe`: Declarative 1-Command 3D, CAD & Cinema DSL

Run the **exact same `.bary` pipe script** across all three tiers (`bary-lite`, `bary`, `bary-pro`) or via the **`bary_run`** MCP tool. Both official examples pass `bary-lite eval` at **`100 / 100` (`passed: true`, `watertight: true`)**:

```bash
# 849 KiB bary-lite: Zero-GPU Multi-Core CPU Path Tracer + ISO STEP AP214 / STL / 3MF / Auto-PCD SVG Blueprint
bary-lite eval examples/cad_bracket.bary
bary-lite render examples/showcase_chronometer.bary -o chronometer_cpu.png --w 960 --h 540 --spp 32
bary-lite export examples/cad_bracket.bary -o servo_flange.step

# 3.79 MiB bary / 53 MiB bary-pro: Metal/Vulkan/DX12 GPU Cinema Path Tracer + ReSTIR DI + OIDN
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

### `bary-lite` (`849 KiB`) — Built-in Multi-Core CPU Path Tracer Showcase

![bary-lite 849 KiB Multi-Core CPU Path Tracer: Chronometer (Left, 4.56s) & Watertight Genus-5 CNC Bracket (Right, 0.76s)](./docs/assets/v3_bary_lite_cpu_pt.png)

*Rendered 100% pure-CPU by the `849.05 KiB` `bary-lite` binary (`960×540 @ 32 SPP` — Heitz GGX VNDF, Area-Light MIS, QMC light stratification, adaptive sampling, Tent AA, 3-pass À-Trous denoiser, Blender 5.3.1 AgX). Both scripts score **`100 / 100` (`watertight: true`)** in `bary-lite eval` (`4.56 s` Chronometer · `0.76 s` CNC Bracket).*

---

## Same-Machine Benchmarks *(Apple M5 10-Core Metal GPU, `1280×720 @ 96 SPP`)*

All 53 plates & 10 videos run on the **exact same Apple M5 (macOS arm64)** with identical geometry, camera pose/FOV/near/shift, and Blender 5.3.1 calibrated **AgX Punchy** color management. Full 4-engine tables (including `bob v1.3.1` and `sculta v0.5.1`) and all 53 plates are in [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md) and [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md).

| Benchmark Scene & Source | Geometry & Key Optics | **Blender 5.3.1 Cycles (`~1.3 GiB`)** | **`bary-pro` `v2.4.47` (`53 MiB`)** | **Verified Speedup & Quality** |
| :--- | :--- | ---: | ---: | :--- |
| **26-Asset Khronos + Poly Haven Suite** | Metallic, Glass, Dispersion, Beer-Lambert, Anisotropy, Iridescence, Sheen, Skinning | `2.46–8.25 s` | **`0.45–1.64 s`** | **Mean `38.45 dB` PSNR · `0.9895` SSIM** · **`2.5×–12.4×` faster** (peak `43.42 dB`, `0.9960` SSIM) |
| **Khronos `ABeautifulGame`** *(Chess)* | **1,498,828 tris** · Glass, wood, marble, 4K PBR | `8.25 s` | **`0.67 s`** | **`12.40×` faster** · **`39.64 dB` PSNR** · **`0.9903` SSIM** |
| **Official Blender `BMW27`** *(Mike Pan)* | **699,578 tris** · Energy-conserving clearcoat, headlamps, studio | `7.65 s` | **`4.25 s`** | **`1.80×` faster** · **`31.07 dB` PSNR** · **`0.9774` SSIM** |
| **Official Blender 3.3 Splash** *(Island City)* | **8,727,929 tris** · 854 instances, 1 GiB Metal storage | `23.18 s` | **`20.75 s`** | **`1.12×` faster than Cycles on 8.73M triangles** |
| **Official Blender `Classroom`** *(C. Seux)* | **604,794 tris** · 1,222 instances, 10 lights, ReSTIR DI | `8.75 s` | **`7.77 s`** | **`1.13×` faster than Cycles** |
| **Official Blender `Barcelona Pavilion`** | **145,459 tris** · Architectural sun/pool interior | `6.68 s` | **`4.99 s`** | **`1.34×` faster** · **`24.85 dB` PSNR** · **`0.9158` SSIM** |
| **Golden-Hour Glass Poolside Villa** | 60.8k tris · 1:1 Nishita sun + glass + capillary water | `22.36 s` | **`5.35 s`** | **`4.18×` faster** · **`22.45 dB` PSNR** · **`0.8231` SSIM** |
| **Rainy Neon Hypercar Tunnel** | 26.0k tris · M=8 Equi-Angular fog + 32 neon lights + wet asphalt | `16.98 s` | **`4.85 s`** | **`3.50×` faster** · **`21.03 dB` PSNR** · **`0.8321` SSIM** |
| **Procedural `.pipe` & CAD Benchmarks** *(12 scenes)* | `v8_engine`, `gear_train`, `flange72`, `hinge`, `mill_slots_bores` | `1.31–3.14 s` | **`88–964 ms`** (`lite`: **`21–415 ms`**) | **`3.26×–14.91×` faster** vs Cycles · `849 KiB` `bary-lite` includes CPU PT + STEP + Auto-PCD SVG |

### Selected Side-by-Side Visual Verification Plates *(Full 53-Plate Gallery → [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md))*

![Official Blender BMW27 (699,578 tris): Bary Pro Left (4.25s, 1.80x faster, 31.07 dB / 0.9774 SSIM) vs Blender 5.3.1 Cycles Right (7.65s)](./docs/assets/showcase_v24/plates/37_official_bmw27.webp)

![Official Blender 3.3 Splash Island Fortress City (8.73M tris, 854 instances): Bary Pro Left (20.75s, 1.12x faster) vs Blender 5.3.1 Cycles Right (23.18s)](./docs/assets/showcase_v24/plates/31_blender_splash_33.webp)

![Official Blender Lone Monk (1.69M tris, 1,615 instances, near=1.12, shift_y=0.071): Bary Pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/plates/32_blender_lone_monk.webp)

![Golden-Hour Glass Villa Poolside: Bary Pro Left (5.35s, 4.18x faster, 22.45 dB) vs Blender 5.3.1 Cycles Right (22.36s)](./docs/assets/showcase_v24/plates/38_cinema_villa_poolside.webp)

![Rainy Neon Hypercar Tunnel: Bary Pro Left (4.85s, 3.50x faster, 21.03 dB) vs Blender 5.3.1 Cycles Right (16.98s)](./docs/assets/showcase_v24/plates/39_cinema_hypercar.webp)

![Native Bary-Pipe Genus-7 Bolted Flange + Auto Ø1.360 m PCD SVG Blueprint + 4-Engine Comparison](./docs/assets/showcase_v24/plates/53_bary_pipe_flange_pcd_blueprint.webp)

---

## Scope & Known Limitations *(What Bary Is — and Is Not)*

Bary is built to be **headless 3D infrastructure** (think *FFmpeg / ImageMagick for 3D, CAD, and path tracing*), not a replacement for an interactive desktop DCC:

- **Not a GUI DCC**: If you need interactive organic sculpting, character animation timelines, complex Blender compositor graphs, or custom Cycles OSL/node shaders, **use Blender** — and export glTF / USD into `bary` when you want fast headless batch rendering or web handoff.
- **Where Cycles Still Wins**: In our 53-scene open-source suite, Cycles with Apple Metal hardware RT is still faster on **2/53 scenes** (`30_blender_splash_40` heavy NPR translucent shells and `32_blender_lone_monk` with 1,615 dense foliage instances). Bary runs pure portable WGSL compute shaders (no vendor-locked OptiX/Metal-RT intrinsics yet), so extremely deep alpha-masked foliage stacks favor hardware RT.
- **Mesh/CSG CAD vs Exact NURBS**: `bary` provides manifold-guarded `f64` CSG + ISO STEP AP214 export tuned for fast AI generation and 3D printing. If you need true analytic B-Rep/NURBS mechanical assemblies and ROS 2 / MuJoCo URDF export, see our sister Rust kernel [`kyrn`](https://github.com/bary-lab/kyrn).
- **Platform Notes**: `bary-lite` and `bary` are zero-dependency binaries on macOS arm64, Linux x86_64, and Windows x86_64. `bary-pro` bundles Apache-2.0 Intel OIDN 2.5.1 dynamic libraries on macOS/Linux (Windows `bary-pro` automatically falls back to built-in 5×5 SVGF).

---

## Core Technical Highlights

1. **Cinema GPU Compute Path Tracer (`wgpu` WGSL Compute)**:
   - **High-Occupancy Ray Tracing**: Depth-15 16-bin/object-sweep SAH TLAS + **48B Hot/Cold SoA `tri_data`** + **Unified Single-Loop Stack-36 TLAS/BLAS** traversal + `std::thread::scope` parallel BLAS (`4×` faster cold build), **Single-Pass Any-Hit Transparent Shadows**, O(1) Walker-Vose Alias Table, and **Instance-Silhouette Adaptive Sampling**.
   - **glTF 2.0 & Blender 5.3.1 Optical Fidelity**: Linear-display **Blender 5.3.1 OCIO AgX** (`RMSE 0.0118`), `KHR_materials_volume` (Beer-Lambert), `KHR_materials_dispersion`, `KHR_materials_anisotropy`, `KHR_materials_iridescence`, `KHR_materials_specular` + F82-Tint, `KHR_materials_sheen`, `KHR_lights_punctual`, `EXT_mesh_gpu_instancing`, skeletal LBS skinning + `anim_time`, Random-Walk SSS, physical camera `near`/`far` & `shift_x`/`shift_y`, **Unbiased Spatiotemporal ReSTIR DI**, M=8 Equi-Angular fog, and 256×128 Sky CDF MIS.
   - **Dual Denoiser Architecture**: Zero-dependency **5×5 B3-Spline SVGF + Temporal Reprojection** in `bary` (`3.72 MiB`), and **Apache-2.0 Intel OpenImageDenoise 2.5.1** in `bary-pro` (`53.05 MiB`).
2. **Sub-850 KiB Zero-GPU Pure-Rust CAD + CPU Path Tracer (`bary-lite`, `849 KiB`)**:
   - **Multi-Core `CpuTlas` SAH-BVH2 CPU Path Tracer** with Heitz GGX VNDF, area-light MIS, adaptive sampling, Tent AA, À-Trous denoiser, and Blender 5.3.1 AgX.
   - **Industrial CAD, DFM Critique & Metrology SVG**: Manifold-guarded `f64` CSG (`genus-7` watertight verified), Bishop-frame `tube()`/`pipe()`, concave beveled `extrude2d()`, 5 mechanical generators (`Lathe`, `SplineLoft`, `InvoluteGear`, `HelicalSpring`, `FacetedBlade`), deterministic DFM/3D-print audit (`eval`), **ISO-10303-21 STEP AP214**, STL, 3MF, and **Auto Ø Bore & Bolt-Circle PCD 4-View SVG Blueprints**.
3. **AI-Native Architecture (Slim 5-Tool Default / 78 Full MCP Tools + `Bary-Pipe`)**:
   - Deflate-compressed MCP catalog & WGSL shaders, direct typed `Bary-Pipe` dispatch, multi-session HTTP `SessionPool`, atomic `scene_batch` with `$alias` bindings & CoW Undo/Redo, and `.barys` v3 (`53×` faster saves).

---

## 7-Crate Acyclic Rust Workspace *(144 Unit Tests · 0 Warnings)*

```text
bary-math     -> SIMD vectors/matrices/quaternions, finite/TRS guards, AABB, Ray, wgpu [0,1] off-axis projections
bary-geo      -> Primitives, 7 CAD generators (Lathe/Loft/Gear/Spring/Blade/SweptTube/Extrude2D), 12-Bin SAH BVH2, HalfEdgeMesh, manifold f64 CSG, sculpt, GeoNodes, physics
bary-scene    -> Stable-ID cycle-safe Scene graph, Principled BSDF v2 + KHR PBR extensions + procedural materials, skeletal Animation & Rig, physical near/shift Camera
bary-command  -> Single Command Bus, CoW snapshot pool, $alias atomic batching, bounded Undo/Redo, .barys v3 I/O
bary-io       -> STEP AP214, STL, 3MF, Auto-PCD 4-View SVG, Multi-Core CpuTlas CPU Path Tracer, Pure-Rust PNG, glTF 2.0, OpenUSD, OBJ, OpenEXR/NPY, BarySceneIR v1, Web HTML
bary-render   -> wgpu 4x MSAA PBR viewport, WGSL Compute Cinema Path Tracer (Deep SAH TLAS + 48B SoA + ReSTIR DI + 5x5 SVGF + AgX), cached Apache-2.0 OIDN 2.x loader
bary-mcp      -> JSON-RPC 2.0 MCP Server (Slim 5-tool default / 78 full tools), Bary-Pipe DSL, DFM/3D-Print Audit, bary-lite / bary / bary-pro binaries
```

---

## Building From Source & Verification

```bash
# Build all 3 optimized release tiers (0 warnings)
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --bin bary
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --features pro --bin bary-pro

# Package self-contained < 100 MB bary-pro bundle (bundles Apache-2.0 OIDN dylibs with @loader_path)
./scripts/package_pro.sh

# Run full test suites & dual Clippy across all tiers (144 unit tests, 0 warnings)
cargo test --workspace --lib --features bary-render/oidn
cargo clippy --workspace --all-targets -- -D warnings -A clippy::chunks_exact_to_as_chunks
cargo clippy -p bary-mcp --no-default-features --bin bary-lite -- -D warnings -A clippy::chunks_exact_to_as_chunks
```

---

## Part of the [Bary Lab](https://github.com/bary-lab) Pure-Rust AI Visual Toolchain

- **[`bary`](https://github.com/bary-lab/bary)** *(this repo)* — Headless 3D, CAD & GPU path tracing (`849 KiB` / `3.79 MiB` / `53 MiB`).
- **[`bary-web`](https://github.com/bary-lab/bary-web)** — `78 KB` Rust WASM + WebGPU browser runtime, `bary/three` 1-line Three.js drop-in, `verify-3d` autofix & `35 KB` zero-CDN HTML export ([Live Demo](https://bary-lab.github.io/bary-web/)).
- Also in the same pure-Rust family: [`kyne`](https://github.com/bary-lab/kyne) *(GPU programmatic video & `bary` post-compositing)* · [`kyrn`](https://github.com/bary-lab/kyrn) *(true B-Rep/NURBS CAD + URDF)* · [`vernis`](https://github.com/bary-lab/vernis) *(headless posters & print PDF)* · [`rulen`](https://github.com/bary-lab/rulen) *(sub-1MB diagrams & Mermaid)* · [`kerndeck`](https://github.com/bary-lab/kerndeck) *(sub-1MB PPTX/PDF decks)*.

## License

Everything in this repository is dual-licensed under **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** — all crates, including the `bary-render` GPU path tracer and `bary-pro` Intel OpenImageDenoise (Apache-2.0) integration. No copyleft, no CLA, no feature gating in the open crates. See [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md) for optional hosted services built on top of the open engine.
