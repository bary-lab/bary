# Bary Studio v2.4.47 — 53-Plate & 10-Video Open-Source Benchmark Gallery

> **100% Mature Open-Source Assets Only · Zero Toy Procedural Scripts**
> Same-machine Apple M5 (10-Core Metal GPU, macOS arm64) apples-to-apples comparison across **Blender 5.3.1 Cycles**, **Bob v1.3.1** (`1.18 MiB`), **Sculta v0.5.1** (`5.29 MiB`), **`bary-lite` v2.4.47** (`849 KiB`, Pure CPU), **`bary` v2.4.47** (`3.67 MiB`, Metal GPU + SVGF), and **`bary-pro` v2.4.47** (`6.37 MiB` binary / `53 MiB` portable bundle with Apache-2.0 OIDN 2.5.1).

## Headline Scorecard

- **53 / 53 Visually Verified Comparison Plates** across Khronos `glTF-Sample-Assets`, Poly Haven 2K CC0 PBR Assets, Official Blender Foundation `.blend` Splash & Demo Scenes (up to **8.73M triangles**!), `a1studmuffin/SpaceshipGenerator` Sci-Fi Capital Ships, Official `Bndrwe/bob` `.pipe` Scenes, Official `wrong-nebula/sculta` CAD Benchmarks, and Native `Bary-Pipe` Genus-7 PCD Blueprints.
- **51 / 53 Plates Beat Blender 5.3.1 Cycles in Render Speed** (`51/53`, median **`4.38×` faster**, up to **`14.91×`** faster; only 147k-tri NPR translucent-shell `30_blender_splash_40` and 1,615-inst `32_blender_lone_monk` trail Apple Metal RT).
- **10 / 10 Animated Comparison Videos Beat Blender 5.3.1 Cycles in Render Speed** (**`1.24×–10.49×` faster**, `48` frames @ `1280×394` / `36` frames @ `1280×672` 4-engine, up to **`35.34 dB` PSNR / `0.9964` SSIM**).
- **Khronos + Poly Haven 26-Asset Photorealistic Parity**: Mean **`38.45 dB` PSNR** & **`0.9895` SSIM** (up to **`43.42 dB` PSNR / `0.9960` SSIM**) while running **`2.5×–12.4×` faster** than Blender Cycles.
- **Stripped Binary Footprint (macOS arm64, same toolchain)**: **`bary-lite` `849.05 KiB` (`869,424 B`, 48 Mach-O pages)** — **`29.6%` smaller than `bob v1.3.1` (`1.18 MiB`)**, **`6.38×` smaller than `sculta v0.5.1` (`5.29 MiB`)**, **`1,568×` smaller than Blender 5.3.1 (`~1.30 GiB`)**; full GPU **`bary` `3.67 MiB` (`3,853,232 B`)** is still **`30.5%` smaller than `sculta`**!

---

## Part I — All 10 Animated Comparison Videos (`10 / 10` Faster Than Blender Cycles)

Every video below is an apples-to-apples multi-frame animation rendered with identical cameras, lighting, and skeletal/keyframe motion, composited side-by-side (`Left = Bary Studio Pro`, `Right = Blender 5.3.1 Cycles`, or 4-quadrant on Video #10).

| # | Video Title & Open-Source Asset | Tris | Frames | `bary-pro` / frame | Blender / frame | Speedup | Mean PSNR | Mean SSIM | WebP Preview |
| :-: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 01 | **SciFiHelmet (Khronos)** | 23,358 | 48 | 188.9 ms | 1288.7 ms | **6.82×** | 35.34 dB | 0.9964 | [`01_scifi_helmet_cyber_orbit.webp`](assets/showcase_v24/videos/01_scifi_helmet_cyber_orbit.webp) (1.94 MiB) |
| 02 | **BrainStem 57-Bone Mech** | 61,666 | 48 | 274.6 ms | 1222.2 ms | **4.45×** | 23.14 dB | 0.9157 | [`02_brainstem_mech_skeletal_action.webp`](assets/showcase_v24/videos/02_brainstem_mech_skeletal_action.webp) (1.95 MiB) |
| 03 | **Dreadnought Titan (152k)** | 152,212 | 48 | 141.4 ms | 1214.9 ms | **8.59×** | 31.62 dB | 0.9915 | [`03_dreadnought_starship_flyby.webp`](assets/showcase_v24/videos/03_dreadnought_starship_flyby.webp) (1.75 MiB) |
| 04 | **Vanguard Battleship (123k)** | 122,977 | 48 | 118.5 ms | 1243.1 ms | **10.49×** | 32.20 dB | 0.9916 | [`04_vanguard_battleship_pass.webp`](assets/showcase_v24/videos/04_vanguard_battleship_pass.webp) (1.58 MiB) |
| 05 | **DragonDispersion Glass** | 134,995 | 48 | 922.4 ms | 1300.3 ms | **1.41×** | 26.42 dB | 0.9829 | [`05_dragon_dispersion_crystal.webp`](assets/showcase_v24/videos/05_dragon_dispersion_crystal.webp) (3.02 MiB) |
| 06 | **Official BMW27 (699k)** | 699,578 | 48 | 1162.7 ms | 1436.7 ms | **1.24×** | 31.02 dB | 0.9922 | [`06_bmw27_official_turntable.webp`](assets/showcase_v24/videos/06_bmw27_official_turntable.webp) (1.09 MiB) |
| 07 | **ABeautifulGame (1.50M)** | 1,498,488 | 48 | 699.2 ms | 1438.3 ms | **2.06×** | 34.29 dB | 0.9963 | [`07_beautiful_game_chess_dolly.webp`](assets/showcase_v24/videos/07_beautiful_game_chess_dolly.webp) (1.04 MiB) |
| 08 | **Villa Nishita Timelapse** | 60,840 | 48 | 1113.0 ms | 2979.1 ms | **2.68×** | 23.62 dB | 0.9421 | [`08_villa_golden_hour_timelapse.webp`](assets/showcase_v24/videos/08_villa_golden_hour_timelapse.webp) (1.77 MiB) |
| 09 | **Hypercar Volumetric Fog** | 25,968 | 48 | 562.2 ms | 1799.5 ms | **3.20×** | 23.91 dB | 0.9433 | [`09_hypercar_neon_tracking.webp`](assets/showcase_v24/videos/09_hypercar_neon_tracking.webp) (1.32 MiB) |
| 10 | **4-Engine Official Bob Gear Train Turntable** | 6,552 | 36 | 88.0 ms (`lite` 13.6 ms, `bob` 167.0 ms) | 731.3 ms | **8.31×** | 27.35 dB | 0.9025 | [`10_4engine_bob_bary_blender_gear_train.webp`](assets/showcase_v24/videos/10_4engine_bob_bary_blender_gear_train.webp) (911 KiB) |

### Embedded Animated WebP Showcase (Side-by-Side: Bary Pro vs Blender 5.3.1 Cycles)

#### Video 01 — SciFiHelmet (Khronos) (`6.82×` faster than Blender · PSNR `35.34 dB` · SSIM `0.9964`)

![SciFiHelmet (Khronos)](assets/showcase_v24/videos/01_scifi_helmet_cyber_orbit.webp)

#### Video 02 — BrainStem 57-Bone Mech (`4.45×` faster than Blender · PSNR `23.14 dB` · SSIM `0.9157`)

![BrainStem 57-Bone Mech](assets/showcase_v24/videos/02_brainstem_mech_skeletal_action.webp)

#### Video 03 — Dreadnought Titan (152k) (`8.59×` faster than Blender · PSNR `31.62 dB` · SSIM `0.9915`)

![Dreadnought Titan (152k)](assets/showcase_v24/videos/03_dreadnought_starship_flyby.webp)

#### Video 04 — Vanguard Battleship (123k) (`10.49×` faster than Blender · PSNR `32.20 dB` · SSIM `0.9916`)

![Vanguard Battleship (123k)](assets/showcase_v24/videos/04_vanguard_battleship_pass.webp)

#### Video 05 — DragonDispersion Glass (`1.41×` faster than Blender · PSNR `26.42 dB` · SSIM `0.9829`)

![DragonDispersion Glass](assets/showcase_v24/videos/05_dragon_dispersion_crystal.webp)

#### Video 06 — Official BMW27 (699k) (`1.24×` faster than Blender · PSNR `31.02 dB` · SSIM `0.9922`)

![Official BMW27 (699k)](assets/showcase_v24/videos/06_bmw27_official_turntable.webp)

#### Video 07 — ABeautifulGame (1.50M) (`2.06×` faster than Blender · PSNR `34.29 dB` · SSIM `0.9963`)

![ABeautifulGame (1.50M)](assets/showcase_v24/videos/07_beautiful_game_chess_dolly.webp)

#### Video 08 — Villa Nishita Timelapse (`2.68×` faster than Blender · PSNR `23.62 dB` · SSIM `0.9421`)

![Villa Nishita Timelapse](assets/showcase_v24/videos/08_villa_golden_hour_timelapse.webp)

#### Video 09 — Hypercar Volumetric Fog (`3.20×` faster than Blender · PSNR `23.91 dB` · SSIM `0.9433`)

![Hypercar Volumetric Fog](assets/showcase_v24/videos/09_hypercar_neon_tracking.webp)

#### Video 10 — 4-Engine Official Bob Gear Train Turntable (`8.31×` faster than Blender · PSNR `27.35 dB` · SSIM `0.9025`)

![4-Engine Official Bob Gear Train Turntable](assets/showcase_v24/videos/10_4engine_bob_bary_blender_gear_train.webp)

---

## Part II — 19 Curated Hero Comparison Plates (Inline WebP Previews)

High-resolution `1280×720` side-by-side & 4-engine comparison plates curated directly in [`docs/assets/showcase_v24/plates/`](assets/showcase_v24/plates/).

### Khronos DamagedHelmet — Cyberpunk Metallic Battle-Worn PBR

![Khronos DamagedHelmet — Cyberpunk Metallic Battle-Worn PBR](assets/showcase_v24/plates/01_damaged_helmet_cyber.webp)

### Khronos DragonDispersion (135k tris) — Spectral Glass & Dispersion

![Khronos DragonDispersion (135k tris) — Spectral Glass & Dispersion](assets/showcase_v24/plates/02_dragon_dispersion.webp)

### Khronos MosquitoInAmber — Beer-Lambert Volume Absorption & Embedded Insect

![Khronos MosquitoInAmber — Beer-Lambert Volume Absorption & Embedded Insect](assets/showcase_v24/plates/03_mosquito_in_amber.webp)

### Khronos ABeautifulGame (1.50M tris) — Full-Board Glass, Wood & Marble Chess

![Khronos ABeautifulGame (1.50M tris) — Full-Board Glass, Wood & Marble Chess](assets/showcase_v24/plates/04_beautiful_game_chess.webp)

### Khronos SciFiHelmet — Hard-Surface Mecha PBR & Visor Reflections

![Khronos SciFiHelmet — Hard-Surface Mecha PBR & Visor Reflections](assets/showcase_v24/plates/16_scifi_helmet_cyber.webp)

### Poly Haven CC0 Chemistry Set — Glassware, Brass & Laboratory Optics

![Poly Haven CC0 Chemistry Set — Glassware, Brass & Laboratory Optics](assets/showcase_v24/plates/18_polyhaven_chemistry_set.webp)

### Poly Haven CC0 Brass Blowtorch — Anisotropic Brushed Brass (43.42 dB PSNR!)

![Poly Haven CC0 Brass Blowtorch — Anisotropic Brushed Brass (43.42 dB PSNR!)](assets/showcase_v24/plates/23_polyhaven_brass_blowtorch.webp)

### Blender 3.3 Official Splash (8.73M tris, 854 inst) — Faster Than Blender Cycles!

![Blender 3.3 Official Splash (8.73M tris, 854 inst) — Faster Than Blender Cycles!](assets/showcase_v24/plates/31_blender_splash_33.webp)

### Blender Official Lone Monk (1.69M tris, 1,615 inst) — Physical near=1.12 & shift_y=0.071

![Blender Official Lone Monk (1.69M tris, 1,615 inst) — Physical near=1.12 & shift_y=0.071](assets/showcase_v24/plates/32_blender_lone_monk.webp)

### Blender Official Classroom (605k tris, 1,222 inst, 10 lights) — ReSTIR DI Faster Than Blender!

![Blender Official Classroom (605k tris, 1,222 inst, 10 lights) — ReSTIR DI Faster Than Blender!](assets/showcase_v24/plates/33_blender_classroom.webp)

### SpaceshipGenerator Dreadnought Titan (152k tris) — Capital Sci-Fi Warship

![SpaceshipGenerator Dreadnought Titan (152k tris) — Capital Sci-Fi Warship](assets/showcase_v24/plates/35_scifi_dreadnought_titan.webp)

### SpaceshipGenerator Vanguard Battleship (123k tris) — 4.07× Faster · 0.9959 SSIM

![SpaceshipGenerator Vanguard Battleship (123k tris) — 4.07× Faster · 0.9959 SSIM](assets/showcase_v24/plates/40_scifi_battleship_vanguard.webp)

### Official Blender BMW27 (699k tris) — 4.25 s vs 7.65 s (1.80× Faster · 31.07 dB / 0.9774 SSIM)

![Official Blender BMW27 (699k tris) — 1.80× Faster · 31.07 dB / 0.9774 SSIM](assets/showcase_v24/plates/37_official_bmw27.webp)

### Golden-Hour Glass Villa Poolside — 5.35 s vs 22.36 s (4.18× Faster · 22.45 dB / 0.8231 SSIM)

![Golden-Hour Glass Villa Poolside — 4.18× Faster · 22.45 dB / 0.8231 SSIM](assets/showcase_v24/plates/38_cinema_villa_poolside.webp)

### Rainy Neon Hypercar Volumetric Fog — 4.85 s vs 16.98 s (3.50× Faster · 21.03 dB / 0.8321 SSIM)

![Rainy Neon Hypercar Volumetric Fog — 3.50× Faster · 21.03 dB / 0.8321 SSIM](assets/showcase_v24/plates/39_cinema_hypercar.webp)

### 4-Engine Showdown: Official Bob v8_engine.pipe (Bob vs bary-lite 849 KiB vs bary-pro vs Blender)

![4-Engine Showdown: Official Bob v8_engine.pipe (Bob vs bary-lite 849 KiB vs bary-pro vs Blender)](assets/showcase_v24/plates/41_bob_v8_engine.webp)

### 4-Engine Showdown: Official Bob gear_train.pipe (Bob vs bary-lite 849 KiB vs bary-pro vs Blender)

![4-Engine Showdown: Official Bob gear_train.pipe (Bob vs bary-lite 849 KiB vs bary-pro vs Blender)](assets/showcase_v24/plates/46_bob_gear_train.webp)

### 4-Engine CAD Showdown: Official Sculta flange72 (Sculta 5.29 MiB vs bary-lite 849 KiB vs bary-pro vs Blender)

![4-Engine CAD Showdown: Official Sculta flange72 (Sculta 5.29 MiB vs bary-lite 849 KiB vs bary-pro vs Blender)](assets/showcase_v24/plates/49_sculta_flange72.webp)

### Native Bary-Pipe Genus-7 Bolted Flange + Auto Ø1.360 m PCD SVG Blueprint + 4-Engine Comparison

![Native Bary-Pipe Genus-7 Bolted Flange + Auto Ø1.360 m PCD SVG Blueprint + 4-Engine Comparison](assets/showcase_v24/plates/53_bary_pipe_flange_pcd_blueprint.webp)

---

## Part III — Complete Machine-Verified Index of All 53 Comparison Plates

### A. Khronos `glTF-Sample-Assets` (01–16) & Poly Haven 2K CC0 Assets (17–26)

| # | Plate | Triangles | `bary-pro` 96 SPP | Blender 5.3.1 | Speedup | PSNR | SSIM |
| :-: | :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| 01 | `01_damaged_helmet_cyber` | 15,452 | 667.8 ms | 3,039.8 ms | **4.55×** | 36.01 dB | 0.9905 |
| 02 | `02_dragon_dispersion` | 134,995 | 1,128.8 ms | 4,888.9 ms | **4.33×** | 34.17 dB | 0.9889 |
| 03 | `03_mosquito_in_amber` | 14,349 | 1,499.4 ms | 5,307.3 ms | **3.54×** | 38.86 dB | 0.9800 |
| 04 | `04_beautiful_game_chess` | 1,498,828 | 665.2 ms | 8,250.3 ms | **12.40×** | 39.64 dB | 0.9903 |
| 05 | `05_glass_hurricane_candle` | 4,126 | 923.1 ms | 5,087.1 ms | **5.51×** | 35.30 dB | 0.9882 |
| 06 | `06_anisotropy_barn_lamp` | 10,203 | 445.7 ms | 4,036.1 ms | **9.06×** | 40.96 dB | 0.9936 |
| 07 | `07_iridescent_dish` | 24,448 | 1,556.7 ms | 4,538.1 ms | **2.92×** | 33.09 dB | 0.9809 |
| 08 | `08_boombox_studio` | 6,036 | 636.6 ms | 2,966.8 ms | **4.66×** | 38.16 dB | 0.9887 |
| 09 | `09_lantern_cyber` | 5,394 | 595.9 ms | 3,265.5 ms | **5.48×** | 40.02 dB | 0.9927 |
| 10 | `10_glam_velvet_sofa` | 4,196 | 908.4 ms | 3,442.9 ms | **3.79×** | 33.93 dB | 0.9789 |
| 11 | `11_sheen_chair` | 39,936 | 918.6 ms | 4,658.2 ms | **5.07×** | 36.91 dB | 0.9870 |
| 12 | `12_water_bottle` | 4,510 | 740.0 ms | 3,109.5 ms | **4.20×** | 43.20 dB | 0.9946 |
| 13 | `13_materials_shoe` | 22,700 | 778.8 ms | 3,770.0 ms | **4.84×** | 41.03 dB | 0.9896 |
| 14 | `14_brainstem_mech` | 61,746 | 1,636.3 ms | 4,155.8 ms | **2.54×** | 32.79 dB | 0.9822 |
| 15 | `15_cesium_truck` | 3,624 | 984.4 ms | 4,315.9 ms | **4.38×** | 41.05 dB | 0.9949 |
| 16 | `16_scifi_helmet_cyber` | 23,358 | 671.4 ms | 3,492.7 ms | **5.20×** | 38.90 dB | 0.9899 |
| 17 | `17_polyhaven_camera_01` | 26,987 | 737.2 ms | 3,086.1 ms | **4.19×** | 40.81 dB | 0.9929 |
| 18 | `18_polyhaven_chemistry_set` | 41,958 | 638.4 ms | 3,524.2 ms | **5.52×** | 41.04 dB | 0.9953 |
| 19 | `19_polyhaven_chandelier` | 26,860 | 665.5 ms | 2,845.1 ms | **4.28×** | 35.21 dB | 0.9911 |
| 20 | `20_polyhaven_bronze_shark` | 7,334 | 557.3 ms | 2,458.8 ms | **4.41×** | 41.29 dB | 0.9921 |
| 21 | `21_polyhaven_bronze_ray` | 1,844 | 600.0 ms | 2,501.4 ms | **4.17×** | 38.37 dB | 0.9909 |
| 22 | `22_polyhaven_digital_watch` | 10,390 | 580.9 ms | 3,691.6 ms | **6.36×** | 40.75 dB | 0.9928 |
| 23 | `23_polyhaven_brass_blowtorch` | 11,750 | 641.0 ms | 2,799.9 ms | **4.37×** | 43.42 dB | 0.9949 |
| 24 | `24_polyhaven_brass_goblets` | 9,600 | 678.7 ms | 3,087.3 ms | **4.55×** | 35.74 dB | 0.9821 |
| 25 | `25_polyhaven_desk_lamp` | 24,102 | 582.5 ms | 2,796.7 ms | **4.80×** | 41.93 dB | 0.9960 |
| 26 | `26_polyhaven_lantern` | 33,902 | 770.5 ms | 2,667.5 ms | **3.46×** | 37.01 dB | 0.9874 |

### B. Official Blender `.blend` Splash/Demo Scenes (27–34, 37), Cinema Scenes (38–39) & Sci-Fi Capital Ships (35–36, 40)

| # | Plate | Triangles | `bary-pro` 96 SPP | Blender 5.3.1 | Speedup | PSNR | SSIM | Notes |
| :-: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 27 | `27_blender_skeleton_xray` | 15,990 | 1,694.0 ms | 3,063.9 ms | **1.81×** | 9.82 dB | 0.5955 | Blender uses custom Cycles Layer-Weight X-ray volume shader graph |
| 28 | `28_blender_monster_sss` | 1,602,400 | 8,770.4 ms | 10.73 s | **1.22×** | 12.89 dB | 0.7596 | Blender uses custom Cycles LIGHT_PATH/BLACKBODY light node graph |
| 29 | `29_blender_splash_52` | 265,912 | 3,174.2 ms | 41.45 s | **13.06×** | 13.88 dB | 0.2897 | Blender hair curves not exported to glTF; lion sculpt 13.06× faster |
| 30 | `30_blender_splash_40` | 1,142,476 | 26.01 s | 13.45 s | **0.52×** | 22.38 dB | 0.8566 | 147k-tri NPR Outline + SkyPaint translucent enclosing shells |
| 31 | `31_blender_splash_33` | 8,727,929 | 20.75 s | 23.18 s | **1.12×** | 15.19 dB | 0.5549 | 8.73M tris, 854 instances — 1.12× FASTER than Blender Cycles! |
| 32 | `32_blender_lone_monk` | 1,687,044 | 11.66 s | 6,420.6 ms | **0.55×** | 12.39 dB | 0.5740 | v2.4.43–44 near=1.12 + shift_y=0.071; Blender glTF drops roof RGB Curves |
| 33 | `33_blender_classroom` | 604,794 | 7,768.8 ms | 8,750.7 ms | **1.13×** | 15.32 dB | 0.5146 | 605k tris, 1,222 instances, 10 lights — ReSTIR DI 1.13× FASTER than Blender! |
| 34 | `34_blender_barcelona` | 145,459 | 4,985.4 ms | 6,678.1 ms | **1.34×** | 24.85 dB | 0.9158 | Official Barcelona Pavilion architectural interior |
| 35 | `35_scifi_dreadnought_titan` | 152,212 | 706.3 ms | 2,372.4 ms | **3.36×** | 36.00 dB | 0.9893 | a1studmuffin/SpaceshipGenerator procedural 152k-tri warship |
| 36 | `36_scifi_cyber_cruiser` | 75,472 | 703.0 ms | 2,482.3 ms | **3.53×** | 36.95 dB | 0.9880 | a1studmuffin/SpaceshipGenerator procedural 75k-tri cruiser |
| 37 | `37_official_bmw27` | 699,578 | 4,254.4 ms | 7,650.0 ms | **1.80×** | 31.07 dB | 0.9774 | Official Mike Pan BMW27 (699k tris, AgX Punchy, OIDN 2.5.1) |
| 38 | `38_cinema_villa_poolside` | 60,840 | 5,351.1 ms | 22.36 s | **4.18×** | 22.45 dB | 0.8231 | Nishita physical sun + glass pool + capillary ripples (4.18× faster!) |
| 39 | `39_cinema_hypercar` | 25,968 | 4,850.0 ms | 16.98 s | **3.50×** | 21.03 dB | 0.8321 | Equi-Angular volumetric fog + 32 neon lights + wet asphalt |
| 40 | `40_scifi_battleship_vanguard` | 122,977 | 716.5 ms | 2,912.7 ms | **4.07×** | 34.82 dB | 0.9959 | a1studmuffin/SpaceshipGenerator Vanguard-Sovereign-777 (0.9959 SSIM!) |

### C. 4-Engine Head-to-Head on Official `Bndrwe/bob` `.pipe` Scenes (41–48)

| # | Official `bob` Scene | Tris | `bob v1.3.1` (`1.18 MiB`, GPU 32) | `bary-lite` (`849 KiB`, CPU 32) | `bary-pro` (GPU 64) | Blender 5.3.1 | `pro` vs Blender | PSNR / SSIM |
| :-: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 41 | `41_bob_v8_engine` | 6,514 | 431.4 ms | **415.4 ms** | **369.7 ms** | 1,673.9 ms | **4.53×** | 31.20 dB / 0.9855 |
| 42 | `42_bob_table_lamp` | 15,718 | 565.8 ms | **33.2 ms** | **327.5 ms** | 1,585.5 ms | **4.84×** | 35.37 dB / 0.9939 |
| 43 | `43_bob_acoustic_guitar` | 2,574 | 306.9 ms | **21.6 ms** | **111.6 ms** | 1,541.7 ms | **13.81×** | 35.93 dB / 0.9946 |
| 44 | `44_bob_studio_product` | 4,798 | 822.0 ms | **115.9 ms** | **964.1 ms** | 3,141.8 ms | **3.26×** | 27.89 dB / 0.8631 |
| 45 | `45_bob_office_chair` | 14,709 | 328.0 ms | **33.6 ms** | **137.7 ms** | 2,049.6 ms | **14.88×** | 36.94 dB / 0.9962 |
| 46 | `46_bob_gear_train` | 6,552 | 494.9 ms | **33.6 ms** | **161.6 ms** | 1,601.3 ms | **9.91×** | 38.71 dB / 0.9977 |
| 47 | `47_bob_bicycle` | 17,884 | 407.0 ms | **42.0 ms** | **265.4 ms** | 1,402.7 ms | **5.29×** | 37.18 dB / 0.9966 |
| 48 | `48_bob_camera_lens` | 19,872 | 223.9 ms | **30.4 ms** | **87.6 ms** | 1,305.8 ms | **14.91×** | 42.97 dB / 0.9991 |

### D. 4-Engine CAD Head-to-Head on Official `wrong-nebula/sculta` Benchmarks (49–52) & Native Bary-Pipe PCD Blueprint (53)

| # | CAD Benchmark | Tris | `sculta v0.5.1` (`5.29 MiB`, flat) | `bary-lite` (`849 KiB`, CPU PT + SVG) | `bary-pro` (GPU PT) | Blender 5.3.1 | `pro` vs Blender | PSNR / SSIM |
| :-: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 49 | `49_sculta_flange72` | 10,144 | 62.1 ms | **88.9 ms** | **246.1 ms** | 1,549.2 ms | **6.30×** | 25.71 dB / 0.9620 |
| 50 | `50_sculta_hinge` | 1,564 | 16.5 ms | **60.6 ms** | **261.0 ms** | 1,870.8 ms | **7.17×** | 22.22 dB / 0.9295 |
| 51 | `51_sculta_mill_slots_bores` | 1,690 | 18.4 ms | **70.2 ms** | **280.3 ms** | 1,720.2 ms | **6.14×** | 23.56 dB / 0.9698 |
| 52 | `52_sculta_bracket_agent` | 3,188 | 33.1 ms | **62.0 ms** | **261.7 ms** | 1,593.9 ms | **6.09×** | 21.79 dB / 0.9138 |
| 53 | `53_bary_pipe_flange_pcd_blueprint` | 2,314 | N/A (Native Bary-Pipe) | **815.2 ms (CSG+STEP+SVG+PT)** | **495.5 ms** | 1,675.1 ms | **3.38×** | 24.89 dB / 0.9700 |

---

## Open-Source Asset Attribution

- **Khronos Group `glTF-Sample-Assets`** (`DamagedHelmet`, `DragonDispersion`, `MosquitoInAmber`, `ABeautifulGame`, `SciFiHelmet`, `BrainStem`, `AnisotropyBarnLamp`, `IridescentDishWithOlives`, `BoomBox`, `Lantern`, `GlamVelvetSofa`, `SheenChair`, `WaterBottle`, `MaterialsVariantsShoe`, `CesiumMilkTruck`, `GlassHurricaneCandleHolder`) — CC-BY / CC0.
- **Poly Haven 2K CC0 Assets & HDRIs** (`camera_01`, `chemistry_set_01`, `chandelier_01`, `bronze_shark`, `bronze_ray`, `digital_watch`, `brass_blowtorch`, `brass_goblets`, `desk_lamp_arm_01`, `lantern_01`, `shanghai_bund_2k.hdr`, `neon_photostudio_2k.hdr`, `studio_small_09_2k.hdr`) — CC0 1.0 Public Domain.
- **Blender Foundation Official Demo & Splash Files** (`bmw27_gpu.blend` by Mike Pan, `classroom.blend` by Christophe Seux, `lone-monk.blend` by Carlo Bergonzini, `pavillon_barcelone_v1.2.blend` by Hamza Cheggour / Claudio Andres, Blender 3.3 / 4.0 / 5.2 Splash Scenes, Monster & Skeleton X-Ray) — CC-BY / CC0.
- **Sci-Fi Procedural Capital Ships**: `a1studmuffin/SpaceshipGenerator` (MIT License) — `Dreadnought Titan` (152k tris), `Vanguard Battleship` (123k tris), `Cyber Cruiser Nova` (75k tris).
- **Competitive Reference Suites**: Official `Bndrwe/bob` v1.3.1 `examples/*.pipe` (8 scenes) & Official `wrong-nebula/sculta` v0.5.1 CAD benchmarks (4 parts).
