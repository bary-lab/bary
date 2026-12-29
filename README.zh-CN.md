# Bary `v2.5.85`

[![CI](https://github.com/bary-lab/bary/actions/workflows/ci.yml/badge.svg)](https://github.com/bary-lab/bary/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bary-lab/bary)](https://github.com/bary-lab/bary/releases/latest)
[![官方展示站](https://img.shields.io/badge/官网-bary--lab.github.io%2Fbary-2ee59d.svg)](https://bary-lab.github.io/bary/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](./LICENSE)

**面向 AI Agent、CI/CD 与 Web 管线的纯 Rust 无头 3D、CAD 与电影级 GPU 路径追踪引擎。**

> **零 Python · 零桌面 GUI 包袱 · 告别 1.3 GiB 庞大运行时。** 按场景选择精准档位：
> - **`bary-lite`（`849 KiB`）** — 纯 CPU 多核路径追踪 + 参数化 CAD / `f64` CSG + DFM 3D 打印质检 + ISO STEP AP214 / STL / 3MF / 自动孔径 PCD 蓝图 + Slim MCP。
> - **`bary`（`3.79 MiB`）** — 零依赖 `wgpu` Metal/Vulkan/DX12 计算着色器路径追踪与实时 PBR 视口（ReSTIR DI、5×5 SVGF、视口 HDRI 天空盒/IBL + Nishita 物理大气天空与自动太阳 + 12 模式程序化微表面 + 天空/玻璃解析高度雾 + ORM 环境光遮蔽 + 焦点聚光阴影、glTF 2.0 骨骼蒙皮/形态键/ORM/`KHR_materials_pbrSpecularGlossiness`、`EXT_mesh_gpu_instancing` 与全量 11/11 Khronos PBR Next 光学扩展、OBJ/MTL 4 通道 PBR 贴图、AgX、OpenUSD `PointInstancer`/`UsdUVTexture`/`DomeLight`/`timeSamples`、`BarySceneIR v1`、6-AOV EXR/NPY）+ 5 工具精简 / 78 工具全量 MCP。
> - **`bary-pro`（`53 MiB`）** — 自包含打包 Apache-2.0 **Intel OpenImageDenoise 2.5.1**；在 **53 套成熟开源资产对比（51/53 更快，中位提速 `4.38×`，最高 `14.91×`）**、**10/10 渲染动画** 及 **3/3 企业级 4K 20 秒六镜头电影级大片（快 `1.30×–2.17×`）** 中全面快于 Blender 5.3.1 Cycles。
>
> **访问 [▶ 官方 4K 交互展示站（含白模↔PBR 拖拽对比）](https://bary-lab.github.io/bary/) · 在 `bary` 中无头创作 → 在 [`bary-web`](https://github.com/bary-lab/bary-web) 浏览器交付（[▶ 在线 WebGPU 演示](https://bary-lab.github.io/bary-web/)）。**

[English README](./README.md) · [**企业级 4K 20 秒大片三部曲**](./docs/SHOWCASE_4K_ENTERPRISE.md) · [**53 图 + 10 视频成熟开源全集画廊**](./docs/SHOWCASE_50_GALLERY.md) · [权威基准报告](./benchmarks/BENCHMARK_REPORT.md) · [全版本演进分析 v0.1→v2.4.47](./docs/EVOLUTION_v0.1_to_v2.4.md) · [架构与治理](./ARCHITECTURE.md) · [变更日志](./CHANGELOG.md)

---

## 企业级 4K 超高清 & 20 秒六镜头电影级大片三部曲 *（3 / 3 全胜 Blender 5.3.1 Cycles）*

> **100% 真实开源资产**，同机 Apple M5 Metal 实测 **原生 4K（`3840×2160 @ 96 SPP`）** 与 **20 秒 6 镜头 4K 宽幅电影对比（`3840×1080 @ 24 fps`，`480 帧`）**（**左 = `bary-pro` `53 MiB` ｜ 右 = Blender 5.3.1 Cycles `1.30 GiB`**）。完整 4K 红框标位板、白模对比与四档矩阵见 [`docs/SHOWCASE_4K_ENTERPRISE.md`](./docs/SHOWCASE_4K_ENTERPRISE.md) 及 [**官网展示页**](https://bary-lab.github.io/bary/)。

| **Track A · 世界地标：巴黎埃菲尔铁塔**（`549,159` 面 · CC-BY-4.0）— **快 `1.30×`**（导入快 `15.3×` · 4K 精度 `32.04 dB`） |
| :---: |
| ![Track A 20 秒 6 镜头埃菲尔铁塔对比：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/enterprise_4k/track_a_eiffel_20s_6shot.webp) |
| *6 种电影级运镜（掠水推镜 / 穿穹仰拍 / 长焦微距滑轨 / 垂直螺旋拉升 / 塔顶环绕 / 无人机大拉远）· `bary-pro 2.79 s/帧` vs Cycles `3.63 s/帧`（单镜最高快 `2.44×`）* |

| **Track B · 企业级城市规划：纽约曼哈顿下城 & 布鲁克林大桥**（`974,433` 面 · 真实 OSM `ODbL`）— **快 `1.38×`**（导入快 `22.7×`） |
| :---: |
| ![Track B 20 秒 6 镜头曼哈顿下城航拍对比：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/enterprise_4k/track_b_manhattan_20s_6shot.webp) |
| *3,605 栋真实三维建筑体块、1,880 条街路、40 座码头、世贸一号楼与布鲁克林大桥 · `bary-pro 3.67 s/帧` vs Cycles `5.08 s/帧`（6 镜赢 5 镜，最高快 `2.30×`）* |

| **Track C · 商业高奢产品 & 13 层精密爆炸装配：Khronos 黄金碳纤计时表**（`106,414` 面 · CC-BY-4.0）— **快 `2.17×`** |
| :---: |
| ![Track C 20 秒 6 镜头高奢计时表商业与爆炸大片对比：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/enterprise_4k/track_c_watch_20s_6shot.webp) |
| *蓝宝石表镜、18K 金甲表圈、3.87 万面滚花表冠与第 5 镜 13 层轴向爆炸拆解 · **6/6 镜头全胜**（`2.88 s/帧` vs `6.26 s/帧`）且 **9/10 原生 4K 静帧更快（最高 `3.38×`）*** |

---

## 实机动态视觉对标 Blender 5.3.1 Cycles *（10 / 10 套动画更快 · Apple M5 Metal）*

> **100% 采用成熟开源资产**（Khronos `glTF-Sample-Assets`、Poly Haven 2K CC0、Blender 官方 `.blend` 演示与启动页场景、`SpaceshipGenerator` 及社区 CAD 基准）。左右分屏动图：**左 = `bary-pro`（`53 MiB`）｜右 = Blender 5.3.1 Cycles（`~1.30 GiB`）**。查看全部 **10 套视频 + 53 套静帧对比图** 请见 [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md)。

| **Khronos `SciFiHelmet`** · 快 `6.82×`（`35.34 dB` / `0.9964` SSIM） | **Khronos `BrainStem` 57 骨骼机甲** · 快 `4.45×`（原生 glTF 蒙皮） |
| :---: | :---: |
| ![SciFiHelmet 动图对比：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/01_scifi_helmet_cyber_orbit.webp) | ![BrainStem 57 骨骼机甲动图对比：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/02_brainstem_mech_skeletal_action.webp) |
| *2.34 万面 · 48 帧 · `188.9 ms/帧` vs Cycles `1,288.7 ms/帧`（快 **`6.82×`**）* | *6.17 万面 · 48 帧 · `274.6 ms/帧` vs Cycles `1,222.2 ms/帧`（快 **`4.45×`**）* |

| **`SpaceshipGenerator` 无畏泰坦战舰（15.2 万面）** · 快 `8.59×`（`0.9915` SSIM） | **Khronos `DragonDispersion` 光谱色散水晶龙** · 快 `1.41×`（`0.9829` SSIM） |
| :---: | :---: |
| ![无畏泰坦战舰 152k 飞掠动图：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/03_dreadnought_starship_flyby.webp) | ![光谱色散水晶龙旋转动图：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/05_dragon_dispersion_crystal.webp) |
| *15.2 万面 · 48 帧 · `141.4 ms/帧` vs Cycles `1,214.9 ms/帧`（快 **`8.59×`**）* | *13.5 万面 · 48 帧 · `922.4 ms/帧` vs Cycles `1,300.3 ms/帧`（快 **`1.41×`**）* |

| **Blender 官方 `BMW27`（69.9 万面）** · 快 `1.24×`（`0.9922` SSIM） | **四引擎同台：程序化齿轮传动箱** · 快 Cycles `8.31×` |
| :---: | :---: |
| ![Blender 官方 BMW27 旋转动图：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/06_bmw27_official_turntable.webp) | ![四引擎齿轮传动箱对比动图：bob v1.3.1 vs bary-lite 849 KiB vs bary-pro vs Blender 5.3.1](./docs/assets/showcase_v24/videos/10_4engine_bob_bary_blender_gear_train.webp) |
| *69.96 万面 · 48 帧 · `1,162.7 ms/帧` vs Cycles `1,436.7 ms/帧`（快 **`1.24×`**）* | *`bary-lite`（849 KiB CPU）`13.6 ms/帧` · `bary-pro` `88.0 ms/帧` · `bob` `167.0 ms/帧` · Cycles `731.3 ms/帧`* |

---

## 10 秒零摩擦极速上手

### 一键安装预编译二进制（SHA-256 校验）

```bash
# macOS (Apple Silicon) & Linux (x86_64) — 默认安装 bary（3.79 MiB 零依赖 GPU 光追 + Slim MCP）
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# 或按需选择档位：
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite   # 849 KiB 纯 CPU CAD + CPU 光追 + STEP
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro    # 53 MiB 自包含专业版 + Apache-2.0 OIDN 2.5
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all    # 安装全部三档
```

```powershell
# Windows (x86_64 PowerShell)
irm https://raw.githubusercontent.com/bary-lab/bary/main/install.ps1 | iex
# 或通过 Scoop / Homebrew 一键安装：
scoop bucket add yingshuaichen https://github.com/yingshuaichen/scoop-bucket && scoop install bary bary-lite
# macOS / Linux Homebrew：
brew tap yingshuaichen/tap && brew install bary bary-lite
```

### 一行接入 Claude Code / Cursor / Antigravity

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
# 或接入 849 KiB 纯 CPU 极速版（适合 Docker / CI / 3D 打印）：
claude mcp add bary-lite -- ~/.local/bin/bary-lite mcp
```

*（默认 Slim MCP 仅暴露 5 个高频工具，`< 720` Tokens；`bary` / `bary-pro` 传入 `--full-tools` 可展开全部 78 个底层工具。完整配置见 [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json)。）*

---

## 三档原生二进制体系 *（同机 macOS arm64 `fat LTO + strip` 实测）*

| 引擎 / 档位 | 实测体积 | 需要 GPU？ | 内置核心能力 | 最佳适用场景 |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** *（轻量版）* | **`848.97 KiB`**（`869,344 B`） | **不需要（纯 CPU）** | 亚 850 KiB 单文件 · 参数化 CAD + 流形保护 `f64` CSG + Bishop 标架 `tube()`/`pipe()` + 凹多边形倒角 `extrude2d()` + DFM 3D 打印质检 + `Bary-Pipe` DSL + **多核 `CpuTlas` SAH-BVH2 CPU 路径追踪器**（GGX VNDF、KHR IOR/Specular/Charlie Sheen、面积光 MIS、自适应采样、AgX）+ **ISO STEP AP214 多装配体实例** / STL / 3MF 实例化 / GLB `EXT_mesh_gpu_instancing` / OBJ / **自动 Ø 孔径与分度圆 PCD 四视图 SVG 蓝图** + Slim 5 工具 MCP | Docker 容器、CI/CD、无显卡服务器、3D 打印、工业 CAD（`STEP`）、极致轻量 AI Agent |
| **`bary`** *（正式版，默认）* | **`3.79 MiB`**（`3,969,456 B`） | **Metal / Vulkan / DX12** *（懒初始化 + CPU 回退）* | 零外部依赖 · 5 工具精简 / 78 工具全量 MCP + **WGSL Compute GPU 路径追踪器与实时 PBR 视口**（15 层深度 SAH TLAS + 48B 热冷 SoA + 36 深度统一栈 TLAS/BLAS、单遍透明阴影、O(1) Walker-Vose 别名表、**无偏时空 ReSTIR DI**、M=8 Equi-Angular 体积雾、视口 HDRI 天空盒/IBL + 12 模式程序化微表面 + 天空/玻璃解析高度雾 + ORM AO + 焦点聚光阴影、256×128 天空 CDF MIS、全量 11/11 Khronos PBR Next 含色散与 glTF 2.0 骨骼蒙皮/形态键/ORM、**5×5 SVGF**、**Blender 5.3.1 AgX**、Float32 OpenEXR / `.npy` 6-AOV、OpenUSD `UsdUVTexture`/`DomeLight`/`timeSamples`、`.barys` v3、`< 40 KB` 动态 WebGPU 单文件 HTML 导出） | **Claude Code、Cursor、Codex、Antigravity**、AI 合成数据管线、无头渲染农场 |
| **`bary-pro`** *（专业版）* | **`53.05 MiB`** *（主程序 + OIDN）* | **Metal / Vulkan / DX12** | 包含 `bary` 全部能力 **+ 自包含打包 Apache-2.0 Intel OpenImageDenoise 2.5.1**（分辨率缓存 Metal/CPU 缓冲区、Apple Silicon 统一内存零拷贝、抗锯齿反照率/法线持续细化、未截断 HDR 输入） | 在高达 **873 万面**的 Blender 官方场景与动画上实现比肩 Cycles 的画质与 **`1.1×–14.9×`** 提速 |
| *Blender 5.3.1（参照）* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *完整交互式桌面 DCC 套件（约 `bary-pro` 的 24.5×、`bary` 的 354×、`bary-lite` 的 1,568×）* | *桌面交互建模、雕刻、绑定与合成制作* |

---

## `Bary-Pipe`：一行声明式 3D / CAD / 电影渲染管道 DSL

**同一份 `.bary` 脚本**横跨三档原生二进制无缝运行。两套官方示例均通过 `bary-lite eval` 满分质检（**`100 / 100`，`passed: true`，`watertight: true`**）：

```bash
# 849 KiB bary-lite：零 GPU 多核 CPU 路径追踪出图 + ISO STEP AP214 / STL / 3MF / 自动 PCD 工程蓝图
bary-lite eval examples/cad_bracket.bary
bary-lite render examples/showcase_chronometer.bary -o chronometer_cpu.png --w 960 --h 540 --spp 32
bary-lite export examples/cad_bracket.bary -o servo_flange.step

# 3.79 MiB bary / 53 MiB bary-pro：Metal/Vulkan/DX12 GPU 电影级光追 + ReSTIR DI + OIDN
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

### `bary-lite`（`849 KiB`）内置多核 CPU 路径追踪实测效果

![bary-lite 849 KiB 多核 CPU 路径追踪：瑞士计时表（左，4.56s）与 5 孔水密 CNC 伺服法兰（右，0.76s）](./docs/assets/v3_bary_lite_cpu_pt.png)

*由 `849.05 KiB` 纯 CPU `bary-lite` 独立渲染（`960×540 @ 32 SPP` — Heitz GGX VNDF、面积光 MIS、QMC 分层光源、自适应采样、Tent AA、3 阶并行 À-Trous 降噪与 Blender 5.3.1 AgX）。两套示例在 `bary-lite eval` 中均为 **`100 / 100` 满分水密**（计时表 `4.56 s` · 伺服法兰 `0.76 s`）。*

---

## 同机实测基准 *（Apple M5 10 核 Metal GPU，`1280×720 @ 96 SPP`）*

全部 **53 套对比图 + 10 套对比视频** 均在同一台 **Apple M5（macOS arm64）** 上以相同几何体、相机参数和 Blender 5.3.1 标定 **AgX Punchy** 执行。完整四引擎对标表（含 `bob v1.3.1` 与 `sculta v0.5.1`）及 53 套图集见 [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md) 与 [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md)。

| 对标场景与开源出处 | 几何规模与核心光学 | **Blender 5.3.1 Cycles（`~1.3 GiB`）** | **`bary-pro` `v2.4.47`（`53 MiB`）** | **实测提速与光学精度** |
| :--- | :--- | ---: | ---: | :--- |
| **26 套 Khronos + Poly Haven 写实资产** | 金属、玻璃、色散、Beer-Lambert、各向异性、彩虹薄膜、天鹅绒、骨骼蒙皮 | `2.46–8.25 s` | **`0.45–1.64 s`** | **平均 `38.45 dB` PSNR · `0.9895` SSIM** · **快 `2.5×–12.4×`**（峰值 `43.42 dB` / `0.9960`） |
| **Khronos `ABeautifulGame`** *（国际象棋）* | **1,498,828 面** · 水晶、木纹、大理石、4K PBR | `8.25 s` | **`0.67 s`** | **快 `12.40×`** · **`39.64 dB` PSNR** · **`0.9903` SSIM** |
| **Blender 官方 `BMW27`** *（Mike Pan）* | **699,578 面** · 能量守恒金属清漆、车灯、棚拍地面 | `7.65 s` | **`4.25 s`** | **快 `1.80×`** · **`31.07 dB` PSNR** · **`0.9774` SSIM** |
| **Blender 3.3 官方启动页** *（岛屿要塞城）* | **8,727,929 面** · 854 实例、1 GiB Metal 显存 | `23.18 s` | **`20.75 s`** | **873 万面超大场景快于 Cycles `1.12×`** |
| **Blender 官方 `Classroom`** *（C. Seux）* | **604,794 面** · 1,222 实例、10 光源、ReSTIR DI | `8.75 s` | **`7.77 s`** | **快于 Cycles `1.13×`** |
| **Blender 官方 `Barcelona Pavilion`** | **145,459 面** · 经典建筑日光与泳池室内 | `6.68 s` | **`4.99 s`** | **快 `1.34×`** · **`24.85 dB` PSNR** · **`0.9158` SSIM** |
| **黄金时刻现代玻璃泳池别墅** | 6.08 万面 · 1:1 Nishita 太阳 + 大面积玻璃 + 毛细水波 | `22.36 s` | **`5.35 s`** | **快 `4.18×`** · **`22.45 dB` PSNR** · **`0.8231` SSIM** |
| **雨夜霓虹超跑隧道** | 2.60 万面 · M=8 Equi-Angular 体积雾 + 32 霓虹灯 + 湿沥青 | `16.98 s` | **`4.85 s`** | **快 `3.50×`** · **`21.03 dB` PSNR** · **`0.8321` SSIM** |
| **程序化 `.pipe` 与 CAD 基准** *（12 场景）* | `v8_engine`、`gear_train`、`flange72`、`hinge`、`mill_slots_bores` | `1.31–3.14 s` | **`88–964 ms`**（`lite` **`21–415 ms`**） | **快 Cycles `3.26×–14.91×`** · `849 KiB` `bary-lite` 内置 CPU 光追 + STEP + 自动 PCD SVG |

### 精选并排实测视觉验收图 *（完整 53 套图集 → [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md)）*

![Blender 官方 BMW27（699,578 面）：左 Bary Pro（4.25s，快 1.80×，31.07 dB / 0.9774 SSIM）vs 右 Blender 5.3.1 Cycles（7.65s）](./docs/assets/showcase_v24/plates/37_official_bmw27.webp)

![Blender 3.3 官方启动页岛屿要塞城（873 万面，854 实例）：左 Bary Pro（20.75s，快 1.12×）vs 右 Blender 5.3.1 Cycles（23.18s）](./docs/assets/showcase_v24/plates/31_blender_splash_33.webp)

![Blender 官方 Lone Monk 建筑场景（169 万面，1,615 实例，物理 near=1.12 与移轴 shift_y=0.071）：左 Bary Pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/plates/32_blender_lone_monk.webp)

![黄金时刻玻璃泳池别墅：左 Bary Pro（5.35s，快 4.18×，22.45 dB）vs 右 Blender 5.3.1 Cycles（22.36s）](./docs/assets/showcase_v24/plates/38_cinema_villa_poolside.webp)

![雨夜霓虹超跑隧道：左 Bary Pro（4.85s，快 3.50×，21.03 dB）vs 右 Blender 5.3.1 Cycles（16.98s）](./docs/assets/showcase_v24/plates/39_cinema_hypercar.webp)

![原生 Bary-Pipe 7 亏格水密螺栓法兰 + 自动 Ø1.360 m 分度圆 PCD 蓝图 + 四引擎对比](./docs/assets/showcase_v24/plates/53_bary_pipe_flange_pcd_blueprint.webp)

---

## 定位边界与已知限制 *（我们适合什么、不替代什么）*

Bary 的目标是成为 **3D、CAD 与路径追踪领域的无头基础设施**（类似 3D 界的 FFmpeg / ImageMagick），而不是替代交互式桌面 DCC：

- **不是桌面 GUI DCC**：如果你需要手工有机雕刻、复杂角色动画时间轴、Blender 合成节点图或 OSL 自定义节点着色器，**Blender 依然是最佳选择**；你可以在 Blender 完成后导出 glTF/USD 交给 `bary` 做极速无头批渲染或 Web 交付。
- **Cycles 依然更快的场景**：在 53 套公开资产实测中，有 **2/53 个场景**（重度半透明壳层的 `30_blender_splash_40` 和含 1,615 棵密集植被实例的 `32_blender_lone_monk`）启用了硬件光追的 Cycles 更快。Bary 目前使用跨平台纯 WGSL Compute 着色器（尚未绑定厂商私有 OptiX/Metal-RT 硬件原语），因此在超深透明叠层植被上硬件光追仍有优势。
- **网格 CSG CAD vs 真 NURBS 内核**：`bary` 提供面向 AI 快速生成与 3D 打印优化的流形保护 `f64` CSG 与 ISO STEP AP214 导出；若你需要严格解析 B-Rep/NURBS 机械装配与 ROS 2 / MuJoCo URDF 导出，请使用同系纯 Rust 内核 [`kyrn`](https://github.com/bary-lab/kyrn)。
- **平台差异说明**：`bary-lite` 与 `bary` 在 macOS arm64、Linux x86_64、Windows x86_64 均为零依赖单文件；`bary-pro` 在 macOS/Linux 自包含打包 Apache-2.0 Intel OIDN 2.5.1 动态库（Windows 版自动回退至内置 5×5 SVGF）。

---

## 核心技术突破

1. **电影级 GPU Compute 路径追踪器（`wgpu` WGSL Compute）**：
   - **高吞吐跨平台光追**：15 层深度 SAH TLAS + **48B 热冷分离 SoA 三角缓冲** + **36 深度单循环统一栈 TLAS/BLAS** 遍历 + `std::thread::scope` 多核并行 BLAS（冷构建提速 `4×`）、**单遍 Any-Hit 透明阴影**、O(1) Walker-Vose 别名表与**实例轮廓自适应采样**。
   - **完整 glTF 2.0 与 Blender 5.3.1 光学对齐**：线性显示域 **Blender 5.3.1 OCIO AgX**（RMSE `0.0118`）、`KHR_materials_volume`（Beer-Lambert）、`KHR_materials_dispersion`、`KHR_materials_anisotropy`、`KHR_materials_iridescence`、`KHR_materials_specular` + F82-Tint、`KHR_materials_sheen`、`KHR_lights_punctual`、`EXT_mesh_gpu_instancing`、骨骼蒙皮 LBS + `anim_time`、Random-Walk SSS、物理相机 `near`/`far` 与建筑移轴 `shift_x`/`shift_y`、**无偏时空 ReSTIR DI**、M=8 Equi-Angular 体积雾与 256×128 天空 CDF MIS。
   - **双轨降噪架构**：`bary`（`3.79 MiB`）内置零依赖 **5×5 B3-Spline SVGF + 时序重投影**；`bary-pro`（`53.05 MiB`）内置 **Apache-2.0 Intel OpenImageDenoise 2.5.1**。
2. **亚 850 KiB 零 GPU 纯 Rust CAD + CPU 光追引擎（`bary-lite`，`849 KiB`）**：
   - **多核 `CpuTlas` SAH-BVH2 CPU 路径追踪器**：内置 Heitz GGX VNDF、面积光 MIS、自适应采样、Tent AA、并行 À-Trous 降噪与 Blender 5.3.1 AgX。
   - **工业级 CAD、DFM 质检与计量级 SVG 蓝图**：流形保护 `f64` CSG（7 亏格水密验证）、Bishop 标架 `tube()`/`pipe()`、凹多边形倒角 `extrude2d()`、5 大机械原语、确定性 DFM/3D 打印质检（`eval`），原生导出 **ISO-10303-21 STEP AP214**、STL、3MF 与 **自动 Ø 孔径/分度圆 PCD 四视图 SVG 工程蓝图**。
3. **AI 原生架构（默认 Slim 5 工具 / 全量 78 MCP 工具 + `Bary-Pipe`）**：
   - Deflate 压缩 MCP 目录与 WGSL 着色器、直接强类型 `Bary-Pipe` 派发、多会话 HTTP `SessionPool`、`$alias` 原子 `scene_batch`、CoW 有界撤销栈与 `.barys` v3（保存提速 `53×`）。

---

## 7 Crate 无环 Rust 工作区 *（144 单元测试 · 零警告）*

```text
bary-math     -> SIMD 向量/矩阵/四元数、有限值/TRS 守卫、AABB、Ray、wgpu [0,1] 离轴移轴投影
bary-geo      -> 基础图元、7 大工业 CAD 原语（Lathe/Loft/Gear/Spring/Blade/SweptTube/Extrude2D）、12-Bin SAH BVH2、HalfEdgeMesh、流形保护 f64 CSG、雕刻、几何节点、物理
bary-scene    -> 稳定 ID 防环场景图、Principled BSDF v2 + 完整 KHR PBR 扩展 + 程序材质、骨骼动画、物理近裁面/移轴相机
bary-command  -> 单一命令总线、CoW 快照池、$alias 原子批处理、有界 Undo/Redo、.barys v3 持久化
bary-io       -> STEP AP214、STL、3MF、自动 PCD 四视图 SVG、多核 CpuTlas CPU 光追、纯 Rust PNG、glTF 2.0、OpenUSD、OBJ、OpenEXR/NPY、BarySceneIR v1、Web HTML
bary-render   -> wgpu 4x MSAA PBR 视口、WGSL Compute 电影光追（15 层 SAH TLAS + 48B SoA + ReSTIR DI + 5x5 SVGF + AgX）、缓存 Apache-2.0 OIDN 2.x 加载器
bary-mcp      -> JSON-RPC 2.0 MCP 服务（默认 Slim 5 工具 / 全量 78 工具）、Bary-Pipe DSL、DFM/3D 打印质检、bary-lite / bary / bary-pro 三档二进制
```

---

## 从源码构建与验证

```bash
# 构建全部三档极致优化 Release 二进制（0 警告）
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --bin bary
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --features pro --bin bary-pro

# 打包 < 100 MB 自包含 bary-pro（自动打包 Apache-2.0 OIDN 动态库并修正 @loader_path）
./scripts/package_pro.sh

# 运行全量测试与双档 Clippy（144 单元测试，0 警告）
cargo test --workspace --lib --features bary-render/oidn
cargo clippy --workspace --all-targets -- -D warnings -A clippy::chunks_exact_to_as_chunks
cargo clippy -p bary-mcp --no-default-features --bin bary-lite -- -D warnings -A clippy::chunks_exact_to_as_chunks
```

---

## 隶属 [Bary Lab](https://github.com/bary-lab) 纯 Rust AI 视觉工具链

- **[`bary`](https://github.com/bary-lab/bary)** *（本仓库）* — 无头 3D、CAD 与 GPU 路径追踪引擎（`849 KiB` / `3.79 MiB` / `53 MiB`）。
- **[`bary-web`](https://github.com/bary-lab/bary-web)** — `78 KB` Rust WASM + WebGPU 浏览器运行时、`bary/three` 一行兼容 Three.js、`verify-3d` 穿模自愈与 `35 KB` 零 CDN 单文件 HTML 交付（[在线演示](https://bary-lab.github.io/bary-web/)）。
- 同系纯 Rust 引擎：[`kyne`](https://github.com/bary-lab/kyne) *（GPU 编程视频与 `bary` 电影级后期合成）* · [`kyrn`](https://github.com/bary-lab/kyrn) *（真 B-Rep/NURBS 机械 CAD 与 URDF）* · [`vernis`](https://github.com/bary-lab/vernis) *（无头海报与印刷级 PDF）* · [`rulen`](https://github.com/bary-lab/rulen) *（亚 1MB 架构图与 Mermaid 引擎）* · [`kerndeck`](https://github.com/bary-lab/kerndeck) *（亚 1MB PPTX/PDF 排版引擎）*。

## 开源许可

本仓库所有 crate（包括 `bary-render` GPU 路径追踪器与 `bary-pro` Apache-2.0 Intel OpenImageDenoise 集成）统一采用 **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** 双许可：无 copyleft、无 CLA、开源 crate 不做功能阉割。详见 [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md)。
