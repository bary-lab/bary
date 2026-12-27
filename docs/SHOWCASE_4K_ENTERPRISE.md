# Bary `v2.5.0` — Enterprise 4K UHD & 20-Second 6-Shot Cinema Showcase Trilogy

> **100% Real Open-Source Assets · Native 4K UHD (`3840×2160 @ 96 SPP`) · 20.0-Second 6-Shot 4K-Wide (`3840×1080 @ 24 fps`, `480 Frames`) Side-by-Side Films · Apple M5 Metal GPU**
>
> All three enterprise flagship tracks pair **`bary-pro` (`53 MiB` self-contained)** against **Blender 5.3.1 Cycles (`~1.30 GiB`)** using identical geometry, HDRI lighting, cameras, sample counts, and AgX color management — plus **`bary` (`3.67 MiB` zero-dep SVGF)** and **`bary-lite` (`849 KiB` pure-CPU)** in 4-tier matrices.

## Trilogy Executive Summary (`3 / 3` 20-Second Cinema Films Faster Than Blender 5.3.1)

| Enterprise Track & Real Open-Source Asset | Triangles | GLB Import Speedup | 20s 6-Shot Film (`480f`, `3840×1080`) | Native 4K Highlights (`3840×2160 @ 96 SPP`) |
| :--- | ---: | ---: | :--- | :--- |
| **Track A · World Landmark**<br>Paris Eiffel Tower (`CC-BY-4.0`, `shatlykxfree`) | `549,159` | **`15.3×`** (`84 ms` vs `1,292 ms`) | **`1.30×` faster** (`22m 17s` vs `29m 03s`)<br>Peak shot **`2.44×`**, `29.61 dB` / `0.9569 wSSIM` | Hero 4K **`32.04 dB` / `0.9821 wSSIM`** (`20.99 s` vs `21.02 s`), Front Elevation **`1.07×`** faster (`33.04 dB`) |
| **Track B · Enterprise Urban Planning**<br>Lower Manhattan & Brooklyn Bridge (`OSM ODbL`) | **`974,433`** | **`22.7×`** (`80 ms` vs `1,804 ms`) | **`1.38×` faster** (`29m 23s` vs `40m 38s`)<br>**5/6 shots won**, peak **`2.30×`** | `3,605` real 3D buildings/parts, `1,880` streets, `40` piers, Clay Masterplan vs PBR 4K, `bary-lite` CPU `1.02 s` |
| **Track C · Commercial Product & Exploded CAD**<br>Khronos Chronograph Watch (`CC-BY-4.0`, 13 parts) | `106,414` | **`2.78×`** (`55 ms` vs `152 ms`) | **`2.17×` faster** (`23m 04s` vs `50m 05s`)<br>**6/6 shots won**, peak **`3.14×`** | **9/10 Native 4K views faster** (**`1.22×–3.38×`**), 13-layer Exploded CAD **`2.54×`** faster (`30.56 dB`) |

---

## Track A · World Landmark — Paris Eiffel Tower (`549,159` Tris · CC-BY-4.0)

*Left: `bary-pro` (`53 MiB`, `2.79 s/f`) vs Right: Blender 5.3.1 Cycles (`1.30 GiB`, `3.63 s/f`) — **20.0 s / 6 Cinema Camera Moves (`1.30×` Faster)**.*

![Track A 20s 6-Shot Cinema Film Comparison: Eiffel Tower](./assets/enterprise_4k/track_a_eiffel_20s_6shot.webp)

| **4K Red-Box Overview + 4 Independent 4K Macro Zooms** | **4K Architectural Clay Maquette vs Full PBR Split** |
| :---: | :---: |
| ![Track A Red-Box 4K Master Board](./assets/enterprise_4k/track_a_master_redbox.webp) | ![Track A Clay vs PBR 4K Split](./assets/enterprise_4k/track_a_clay_vs_pbr.webp) |

| **20s 6-Shot Cinema Storyboard (`3840×1080` Pairs)** | **4-Tier Engine Matrix (`849 KiB → 3.67 MiB → 53 MiB → 1.30 GiB`)** |
| :---: | :---: |
| ![Track A 6-Shot Storyboard](./assets/enterprise_4k/track_a_storyboard.webp) | ![Track A 4-Tier Matrix](./assets/enterprise_4k/track_a_4tier.webp) |

---

## Track B · Enterprise Urban Planning — Lower Manhattan & Brooklyn Bridge (`974,433` Tris · OSM ODbL)

*Real live OpenStreetMap GIS dataset (`9,489` elements: `3,605` 3D buildings & `building:part` setbacks, `1,880` roads, `826` parks, `40` piers, One WTC `541 m`, and Brooklyn Bridge). Left: `bary-pro` (`3.67 s/f`) vs Right: Blender 5.3.1 Cycles (`5.08 s/f`) — **20.0 s / 6 Drone Aerial Moves (`1.38×` Faster, 5/6 Shots Won)**.*

![Track B 20s 6-Shot Drone Aerial Cinema Comparison: Lower Manhattan](./assets/enterprise_4k/track_b_manhattan_20s_6shot.webp)

| **4K Wide Urban Masterplan Red-Box + 4 Independent 4K Zooms** | **4K Planning Maquette White-Model vs Full PBR Split** |
| :---: | :---: |
| ![Track B Red-Box 4K Urban Master Board](./assets/enterprise_4k/track_b_master_redbox.webp) | ![Track B Clay Maquette vs PBR 4K Split](./assets/enterprise_4k/track_b_clay_vs_pbr.webp) |

| **20s 6-Shot Drone Aerial Storyboard** | **4-Tier Engine Matrix (974K-Tri City · `bary-lite` CPU `1.02 s`)** |
| :---: | :---: |
| ![Track B 6-Shot Storyboard](./assets/enterprise_4k/track_b_storyboard.webp) | ![Track B 4-Tier Matrix](./assets/enterprise_4k/track_b_4tier.webp) |

---

## Track C · Commercial Product & 13-Layer Exploded CAD — Khronos Chronograph Watch (`106,414` Tris · CC-BY-4.0)

*Khronos Group CC-BY-4.0 13-part luxury gold & carbon-fiber chronograph with sapphire crystal, knurled crown/pushers (`38,668` tris), 8 PBR textures, SolidWorks clay mode, and seamless Shot-5 13-layer axial exploded assembly. Left: `bary-pro` (`2.88 s/f`) vs Right: Blender 5.3.1 Cycles (`6.26 s/f`) — **20.0 s / 6 Commercial Shots (`2.17×` Faster, 6/6 Shots Won)**.*

![Track C 20s 6-Shot Luxury Watch Commercial Comparison](./assets/enterprise_4k/track_c_watch_20s_6shot.webp)

| **4K Commercial Red-Box + 4 Extreme Horology Macro Zooms** | **4K SolidWorks Clay vs Luxury PBR Split** |
| :---: | :---: |
| ![Track C Red-Box 4K Master Board](./assets/enterprise_4k/track_c_master_redbox.webp) | ![Track C Clay vs PBR 4K Split](./assets/enterprise_4k/track_c_clay_vs_pbr.webp) |

| **4K 13-Layer Exploded CAD + 3.5× Native Crop (`2.54×` Faster, `30.56 dB`)** | **4-Tier Engine Matrix (`bary-pro` `2.12×` Faster at 4K · `bary-lite` `0.70 s`)** |
| :---: | :---: |
| ![Track C Exploded 4K Comparison](./assets/enterprise_4k/track_c_exploded_compare.webp) | ![Track C 4-Tier Matrix](./assets/enterprise_4k/track_c_4tier.webp) |
