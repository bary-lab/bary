# Bary `v2.3.10+` 3-Tier (`bary-lite` / `bary` / `bary-pro`) vs Blender 5.3.1 Cycles — Same-Machine Benchmark Report (Apple M5 Metal GPU)

> **Test Hardware**: Apple M5 (10-Core Metal GPU, macOS arm64, Unified Memory), Blender 5.3.1 (`/opt/homebrew/bin/blender`).
> **Fairness Protocol**: Identical geometry (including official Blender demo scene `BMW27` exported with realized collection instances), identical camera pose/FOV, identical `1280×720` resolution, identical sample count (`96 SPP`), Blender 5.3.1 calibrated **AgX Punchy**, and native denoisers (Blender Cycles Metal + OIDN vs `bary` 5×5 B3-Spline SVGF vs `bary-pro` bundled Apache-2.0 OIDN 2.5.1). All Blender timings exclude first-run Metal shader compilation warm-up.

---

## 1. Binary Size & Footprint Comparison (macOS arm64 `fat LTO + strip`)

| Engine / Tier | Total Footprint | GPU Required? | Built-in Renderer & CAD I/O |
| :--- | ---: | :---: | :--- |
| **`bary-lite`** | **`898 KiB` (`919,632 B`)** | No (Pure CPU) | **Multi-Core SAH-BVH2 CPU Path Tracer** (Tent AA + multi-sample aux normals + AgX) + **ISO STEP AP214** / STL / 3MF / GLB / OBJ / 4-View SVG + `Bary-Pipe` + Slim 5-Tool MCP |
| *`bob` (reference)* | *`~1,100 KiB`* | *No* | *Basic CPU preview (no path tracer, no STEP)* |
| *`sculta` (reference)* | *`~1,200–1,700 KiB`* | *Optional* | *Basic sculpting/preview* |
| **`bary`** *(Standard)* | **`3.82 MiB` (`4,002,672 B`)** | Metal / Vulkan / DX12 | Standalone WGSL GPU Path Tracer + Unified TLAS/BLAS + O(1) Walker-Vose Alias Table + Adaptive Sampling + **ReSTIR DI** + **5×5 SVGF** + Float32 EXR/NPY + 78 MCP tools |
| **`bary-pro`** *(Portable Bundle)* | **`53.05 MiB`** (`< 100 MiB`) | Metal / Vulkan / DX12 | Everything in `bary` + self-contained Apache-2.0 **Intel OIDN 2.5.1** (`bary-pro` 3.83 MiB + `lib/` 49.15 MiB via `@loader_path`, `cleanAux = true`, batched 3-AOV readback) |
| *Blender 5.3.1 (reference)* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *Full desktop DCC (`24.5×` larger than `bary-pro`, `340×` larger than `bary`, `1,480×` larger than `bary-lite`)* |

---

## 2. Official Blender Demo Scene: `BMW27` (Mike Pan, 699,578 Triangles, `1280×720`)

Source: Official Blender Foundation `bmw27_gpu.blend` (wheel collection instances realized via `duplicates_make_real`, exported identically to `.glb`, rendered at `1280×720`, `AgX Punchy`).

| Renderer & Configuration | Asset Import | Render Time | Mean Lum | PSNR vs 512 SPP GT | SSIM vs 512 SPP GT | HF Noise (`hf_med`) | Speedup vs Cycles |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| **Blender 5.3.1 Cycles** (`96 SPP`, OIDN) | `670 ms` | `7.65 s` | `0.2663` | `44.97 dB` | `0.9958` | `0.00154` | `1.00×` *(reference)* |
| **`bary` Standard `3.82 MiB`** (`96 SPP`, 5×5 SVGF) | **`149.5 ms`** | **`6.28 s`** | `0.2737` | `29.06 dB` | `0.9308` | **`0.00035`** | **`1.22×` faster** · `4.40×` lower HF noise |
| **`bary-pro` `53.05 MiB`** (`96 SPP`, OIDN 2.5.1) | **`137.8 ms`** | **`6.54 s`** | `0.2721` | **`30.79 dB`** | **`0.9716`** | **`0.00042`** | **`1.17×` faster** · `3.67×` lower HF noise · **`4.86×` faster import** |
| **`bary-pro` `53.05 MiB`** (`192 SPP`, OIDN 2.5.1) | **`137.8 ms`** | **`11.79 s`** | `0.2722` | **`30.77 dB`** | **`0.9724`** | **`0.00042`** | Adaptive sampling cuts 192 SPP by `-2.95 s` vs `v2.3.1` |

- **Visual plate**: [`docs/assets/v3_bmw27_pro_vs_blender.png`](../docs/assets/v3_bmw27_pro_vs_blender.png) (`+2.17 dB` PSNR and `+0.012` SSIM leap from `v2.2.0` → `v2.3.6` via Tent AA, multi-sample aux normals, OIDN `cleanAux = true`, and Fresnel-driven energy-conserving automotive Clearcoat).

---

## 3. Cinema, Architectural & Sci-Fi Animation Benchmarks (Apple M5 Metal GPU)

| Scene | Key Optics | **Blender 5.3.1 Cycles** | **`bary-pro` `v2.2.0`** | **`bary-pro` `v2.3.6+`** | **Verified Gain vs Cycles** |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **Golden-Hour Glass Poolside Villa** (`96 SPP`) | 109 entities · 1:1 Nishita azimuth + glass + capillary water | `22.36 s` (`hf 0.00195`) | `12.25 s` (`PSNR 15.40`, `SSIM 0.644`) | **`10.20 s`** (**`PSNR 19.96 dB`**, **`SSIM 0.7924`**, `hf 0.00147`) | **2.19× faster** · **`+4.56 dB` PSNR / `+0.149` SSIM leap** |
| **Rainy Neon Hypercar Tunnel** (`96 SPP`) | Equi-Angular fog + 32 neon lights + silky wet asphalt + Fresnel clearcoat | `16.98 s` (`hf 0.00154`) | `7.60 s` (`PSNR 17.34`, `SSIM 0.745`) | **`5.91 s`** (**`PSNR 19.69 dB`**, **`SSIM 0.8149`**, `hf 0.00063`) | **2.87× faster** · **`+2.35 dB` PSNR / `+0.070` SSIM leap** · `2.44×` cleaner |
| **AURELIA-IX Mechanical Cyber-Fish** (`36f @ 720×405, 36 SPP`) | 131 articulated CAD parts · 70.5k tris · dispersive sapphire fins + gears | — | — | **`26.4 s` total (`0.73 s/frame`)** | `700.5 KiB` seamless looping WebP ([`v24_cyber_fish_pro.webp`](../docs/assets/v24_cyber_fish_pro.webp)) |
| **VALKYRIE-07 Cyberpunk Mecha** (`36f @ 720×405, 36 SPP`) | 100 articulated CAD parts · 67.7k tris · gyro gears + sapphire shield + wet floor | — | — | **`21.7 s` total (`0.60 s/frame`)** | `805.0 KiB` seamless looping WebP ([`v24_cyber_mech_pro.webp`](../docs/assets/v24_cyber_mech_pro.webp)) |
| **Hypercar 30-Frame Tracking A/B** (`640×360 @ 32 SPP`) | Spinning titanium wheels + wet-asphalt reflections + volumetric fog | `~97.5 s` *(est. 30/60 of 194.9s)* | — | **`16.6 s` total (`0.55 s/frame`)** | `794.7 KiB` side-by-side WebP ([`v24_hypercar_vs_blender.webp`](../docs/assets/v24_hypercar_vs_blender.webp)) |

---

## 4. `bary-lite` (`898 KiB`) Zero-GPU Multi-Core CPU Path Tracer & STEP Benchmark

| Script | Triangles | Resolution & SPP | Pure-CPU Engine Highlights | Additional Outputs |
| :--- | ---: | :--- | :--- | :--- |
| `examples/showcase_chronometer.bary` | `38,608` | `960×540 @ 32 SPP` | Tent AA, multi-sample aux normals, 3-pass 5×5 À-Trous, Blender 5.3.1 AgX | STL, 3MF, STEP, 4-View SVG, GLB |
| `examples/cad_bracket.bary` | `7,837` | `960×540 @ 32 SPP` | Pure-Rust zero-GPU multi-core `std::thread::scope` SAH-BVH2 | `1.2 MB` ISO-10303-21 `.step`, STL, 3MF, SVG |

- **Visual plate**: [`docs/assets/v3_bary_lite_cpu_pt.png`](../docs/assets/v3_bary_lite_cpu_pt.png)

---

## 5. Reproducing From Source

```bash
# 1. Build all 3 release-lite tiers & package self-contained bary-pro (< 100 MB)
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --bin bary
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --features pro --bin bary-pro
./scripts/package_pro.sh

# 2. Run zero-GPU bary-lite CPU path trace & ISO STEP export
./target/release-lite/bary-lite render examples/showcase_chronometer.bary -o /tmp/lite_chrono.png --w 960 --h 540 --spp 32
./target/release-lite/bary-lite export examples/cad_bracket.bary -o /tmp/bracket.step

# 3. Reproduce animated Sci-Fi WebP showcases via bary-pro
python3 examples/scifi_cyber_fish.py full
python3 examples/scifi_cyber_mech.py full
python3 examples/compose_hypercar_comparison_webp.py
```
