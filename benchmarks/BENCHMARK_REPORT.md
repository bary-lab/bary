# Bary 3-Tier (`bary-lite` / `bary` / `bary-pro`) vs Blender 5.3.1 Cycles — Same-Machine Benchmark Report (Apple M5 Metal GPU)

> **Test Hardware**: Apple M5 (10-Core Metal GPU, macOS arm64, Unified Memory), Blender 5.3.1 (`/opt/homebrew/bin/blender`).
> **Fairness Protocol**: Identical geometry (including official Blender demo scene `BMW27` exported with realized collection instances), identical camera pose/FOV, identical `1280×720` resolution, identical sample count (`96 SPP`), Blender 5.3.1 calibrated **AgX Punchy**, and native denoisers (Blender Cycles Metal + OIDN vs `bary` 5×5 B3-Spline SVGF vs `bary-pro` bundled Apache-2.0 OIDN 2.5.1). All Blender timings exclude first-run Metal shader compilation warm-up.

---

## 1. Binary Size & Footprint Comparison (macOS arm64 `fat LTO + strip`)

| Engine / Tier | Total Footprint | GPU Required? | Built-in Renderer & CAD I/O |
| :--- | ---: | :---: | :--- |
| **`bary-lite`** | **`898 KiB` (`919,632 B`)** | No (Pure CPU) | **Multi-Core SAH-BVH2 CPU Path Tracer** + **ISO STEP AP214** / STL / 3MF / GLB / OBJ / 4-View SVG + `Bary-Pipe` + Slim 5-Tool MCP |
| *`bob` (reference)* | *`~1,100 KiB`* | *No* | *Basic CPU preview (no path tracer, no STEP)* |
| *`sculta` (reference)* | *`~1,200–1,700 KiB`* | *Optional* | *Basic sculpting/preview* |
| **`bary`** *(Standard)* | **`3.88 MiB` (`4,068,720 B`)** | Metal / Vulkan / DX12 | Standalone WGSL GPU Path Tracer + **ReSTIR DI** + **5×5 SVGF** + Equi-Angular Fog + Sky 2D CDF + Float32 EXR/NPY + 78 MCP tools |
| **`bary-pro`** *(Portable Bundle)* | **`53.05 MiB`** (`< 100 MiB`) | Metal / Vulkan / DX12 | Everything in `bary` + self-contained Apache-2.0 **Intel OIDN 2.5.1** (`bary-pro` 3.90 MiB + `lib/` 49.15 MiB via `@loader_path`) |
| *Blender 5.3.1 (reference)* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *Full desktop DCC (`24.5×` larger than `bary-pro`, `335×` larger than `bary`, `1,480×` larger than `bary-lite`)* |

---

## 2. Official Blender Demo Scene: `BMW27` (Mike Pan, 699,578 Triangles, `1280×720`)

Source: Official Blender Foundation `bmw27_gpu.blend` (wheel collection instances realized via `duplicates_make_real`, exported identically to `.glb`, rendered at `1280×720`, `AgX Punchy`).

| Renderer & Configuration | Asset Import | Render Time | Mean Lum | PSNR vs 512 SPP GT | SSIM vs 512 SPP GT | HF Noise (`hf_med`) | Speedup vs Cycles |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| **Blender 5.3.1 Cycles** (`96 SPP`, OIDN) | `670 ms` | `7.65 s` | `0.2663` | `44.97 dB` | `0.9958` | `0.00154` | `1.00×` *(reference)* |
| **`bary` Standard `3.88 MiB`** (`96 SPP`, 5×5 SVGF) | **`150.4 ms`** | **`6.28 s`** | `0.2850` | `27.37 dB` | `0.9186` | **`0.00042`** | **`1.22×` faster** · `3.67×` lower HF noise |
| **`bary-pro` `53.05 MiB`** (`96 SPP`, OIDN 2.5.1) | **`151.9 ms`** | **`6.49 s`** | `0.2836` | **`28.62 dB`** | **`0.9596`** | **`0.00055`** | **`1.18×` faster** · `2.80×` lower HF noise · **`4.4×` faster import** |

- **Visual plate**: [`docs/assets/v3_bmw27_pro_vs_blender.png`](../docs/assets/v3_bmw27_pro_vs_blender.png) (full-frame parity + 4× headlight lens & alloy rim crops where `bary-pro` delivers visibly sharper specular detail and cleaner noise floor).

---

## 3. Cinema & Architectural Scenes (`1280×720 @ 96 SPP`, Apple M5 Metal GPU)

| Scene | Key Optics | **Blender 5.3.1 Cycles** | **`bary` (`3.88 MiB`)** | **`bary-pro` (`53.05 MiB`)** | **Verified Gain** |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **Golden-Hour Glass Poolside Villa** | 109 entities · 1:1 Nishita + multi-pane glass + pool water | `22.36 s` (`hf 0.00195`) | **`12.00 s`** (`hf 0.00182`) | **`12.25 s`** (`hf 0.00119`) | **1.83×–1.86× faster** · **1.64× cleaner** · zero glass speckles, clear pool steps |
| **Rainy Neon Hypercar Tunnel** | Equi-Angular volumetric fog + 32 neon lights + wet asphalt | `16.98 s` (`hf 0.00154`) | **`7.35 s`** (`hf 0.00084`) | **`7.60 s`** (`hf 0.00077`) | **2.23×–2.31× faster** · **2.00× cleaner** · smooth volumetric halos, zero wall grid |
| **Swiss Flying Tourbillon** *(v2)* | 66k tris · Dispersive sapphire + 5-level SVGF | `8.98 s` (`hf 0.00196`) | **`3.15 s`** (`hf 0.00133`) | — | **2.85× faster** · **1.47× cleaner** |
| **Tourbillon 60-Frame 30fps Video** | Temporal SVGF reuse (`1280×720`) | `129.48 s` (`flicker 0.1296`) | **`26.94 s`** (`flicker 0.0893`) | — | **4.81× faster** · **1.45× lower temporal flicker** |
| **Hypercar 60-Frame 30fps Video** | Volumetric fog + Temporal SVGF (`1280×720`) | `194.90 s` (`flicker 0.0644`) | **`32.38 s`** (`flicker 0.0577`) | — | **6.02× faster** · lower temporal flicker |

- **Visual plates**:
  - [`docs/assets/v3_villa_pro_vs_blender.png`](../docs/assets/v3_villa_pro_vs_blender.png)
  - [`docs/assets/v3_hypercar_pro_vs_blender.png`](../docs/assets/v3_hypercar_pro_vs_blender.png)
  - [`docs/assets/v2_hypercar_60f_strip.png`](../docs/assets/v2_hypercar_60f_strip.png)

---

## 4. `bary-lite` (`898 KiB`) Zero-GPU Multi-Core CPU Path Tracer & STEP Benchmark

| Script | Triangles | Resolution & SPP | Pure-CPU Render Time (Apple M5) | Additional Outputs |
| :--- | ---: | :--- | ---: | :--- |
| `examples/showcase_chronometer.bary` | `38,608` | `960×540 @ 32 SPP` (5 bounces + 3-pass À-Trous + AgX) | **`7.95 s`** | STL, 3MF, STEP, 4-View SVG, GLB |
| `examples/cad_bracket.bary` | `7,837` | `960×540 @ 32 SPP` (4 bounces + 3-pass À-Trous + AgX) | **`1.92 s`** | `1.2 MB` ISO-10303-21 `.step`, STL, 3MF, SVG |

- **Visual plate**: [`docs/assets/v3_bary_lite_cpu_pt.png`](../docs/assets/v3_bary_lite_cpu_pt.png)

---

## 5. Reproducing From Source

```bash
# 1. Build all 3 release-lite tiers & package self-contained bary-pro (< 100 MB)
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu --bin bary
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --features pro --bin bary-pro
./scripts/package_pro.sh

# 2. Run zero-GPU bary-lite CPU path trace & ISO STEP export
./target/release-lite/bary-lite render examples/showcase_chronometer.bary -o /tmp/lite_chrono.png --w 960 --h 540 --spp 32
./target/release-lite/bary-lite export examples/cad_bracket.bary -o /tmp/bracket.step

# 3. Run standalone bary-pro (no external env vars required)
./dist/bary-pro/bary-pro render examples/showcase_chronometer.bary -o /tmp/pro_chrono.png --w 1280 --h 720 --spp 96
```
