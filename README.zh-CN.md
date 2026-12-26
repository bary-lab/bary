# Bary `v2.4.47`

**最低仅 `849 KiB`（`bary-lite` 零 GPU CAD 与多核 CPU 光追）· `3.67 MiB` 零依赖无头 GPU 光追引擎（`bary`）· `53 MiB` 电影级神经降噪专业版（`bary-pro`，`< 100 MB`）。无头优先：AI 负责创作，人在 [`bary-web`](https://github.com/bary-lab/bary-web) 浏览器里审片。**

*一套纯 Rust 代码库。零 Python、零桌面 GUI 包袱、告别 1.3 GiB 庞然大物。三档精准定位透明标注：极速轻量版 **`bary-lite`（`849.05 KiB`，48 个 Mach-O 页）** 体积比 **`bob v1.3.1`（`1.18 MiB`）小 `29.6%`**、比 **`sculta v0.5.1`（`5.29 MiB`）小 `6.38×`**，却内置**多核 `CpuTlas` SAH-BVH2 CPU 路径追踪器 + 流形保护 `f64` CSG + ISO STEP AP214 + DFM 制造质检 + 自动孔径/分度圆 PCD 工程蓝图**；正式版 **`bary`（`3.67 MiB`）** 体积依然比 `sculta` 小 `30.5%`，零外部依赖集成 **15 层深度 SAH TLAS + 48B 热冷 SoA + 单遍透明阴影 + 无偏时空 ReSTIR DI + 5×5 SVGF**；专业版 **`bary-pro`（`53.05 MiB` 自包含包）** 内置 Apache-2.0 **Intel OpenImageDenoise 2.5.1**，在 **53 套成熟开源资产对比图（`51/53` 渲染速度快于 Blender 5.3.1 Cycles，中位提速 `4.38×`，最高 `14.91×`，含 873 万面 Blender 3.3 官方大场景！）** 与 **10 套实机渲染对比视频（`10/10` 全部快于 Blender Cycles，`1.24×–10.49×`）** 中全线领跑。*

[English README](./README.md) · [**53 图 + 10 视频成熟开源全集画廊**](./docs/SHOWCASE_50_GALLERY.md) · [全版本演进分析 v0.1→v2.4.47](./docs/EVOLUTION_v0.1_to_v2.4.md) · [权威基准报告](./benchmarks/BENCHMARK_REPORT.md) · [架构与治理](./ARCHITECTURE.md) · [变更日志](./CHANGELOG.md) · [许可说明](./LICENSE-COMMERCIAL.md)

---

## 成熟开源资产实机动态对比 *（10 / 10 套渲染视频全部快于 Blender 5.3.1 Cycles · Apple M5 Metal 提速 `1.24×–10.49×`）*

> **100% 采用成熟开源资产**（Khronos `glTF-Sample-Assets`、Poly Haven 2K CC0、Blender 官方 `.blend` 演示与启动页场景、`a1studmuffin/SpaceshipGenerator` 科幻主力战舰、`Bndrwe/bob` 官方 `.pipe` 与 `wrong-nebula/sculta` 官方 CAD 基准）。左右分屏动图：**左 = `bary-pro`（`53 MiB`）｜右 = Blender 5.3.1 Cycles（`~1.30 GiB`）**。查看全部 **10 套视频 + 53 套静帧对比图** 请见 [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md)。

| **Khronos `SciFiHelmet`** · 快 `6.82×`（`35.34 dB` / `0.9964` SSIM） | **Khronos `BrainStem` 57 骨骼机甲** · 快 `4.45×`（原生 glTF 蒙皮动画） |
| :---: | :---: |
| ![SciFiHelmet 动图对比：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/01_scifi_helmet_cyber_orbit.webp) | ![BrainStem 57 骨骼机甲动图对比：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/02_brainstem_mech_skeletal_action.webp) |
| *2.34 万面 · 48 帧 · `188.9 ms/帧` vs Cycles `1,288.7 ms/帧`（快 **`6.82×`**）* | *6.17 万面 · 48 帧 · `274.6 ms/帧` vs Cycles `1,222.2 ms/帧`（快 **`4.45×`**）* |

| **`SpaceshipGenerator` 无畏泰坦战舰（15.2 万面）** · 快 `8.59×`（`0.9915` SSIM） | **Khronos `DragonDispersion` 光谱色散水晶龙** · 快 `1.41×`（`0.9829` SSIM） |
| :---: | :---: |
| ![无畏泰坦战舰 152k 飞掠动图：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/03_dreadnought_starship_flyby.webp) | ![光谱色散水晶龙旋转动图：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/05_dragon_dispersion_crystal.webp) |
| *15.2 万面 · 48 帧 · `141.4 ms/帧` vs Cycles `1,214.9 ms/帧`（快 **`8.59×`**）* | *13.5 万面 · 48 帧 · `922.4 ms/帧` vs Cycles `1,300.3 ms/帧`（快 **`1.41×`**）* |

| **Blender 官方 `BMW27`（69.9 万面）** · 快 `1.24×`（`0.9922` SSIM） | **四引擎同台：`bob` 官方齿轮传动箱** · 快 Cycles `8.31×` |
| :---: | :---: |
| ![Blender 官方 BMW27 旋转动图：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/videos/06_bmw27_official_turntable.webp) | ![四引擎齿轮传动箱对比动图：bob v1.3.1 vs bary-lite 849 KiB vs bary-pro vs Blender 5.3.1](./docs/assets/showcase_v24/videos/10_4engine_bob_bary_blender_gear_train.webp) |
| *69.96 万面 · 48 帧 · `1,162.7 ms/帧` vs Cycles `1,436.7 ms/帧`（快 **`1.24×`**）* | *`bary-lite`（849 KiB CPU）`13.6 ms/帧` · `bary-pro` `88.0 ms/帧` · `bob` `167.0 ms/帧` · Cycles `731.3 ms/帧`* |

---

## 三档原生二进制体系（同机 macOS arm64 `fat LTO + strip` 实测）

| 引擎 / 档位 | 实测完整体积 | 需要 GPU？ | 内置核心能力 | 最佳适用场景 |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** *（轻量/极速版）* | **`849.05 KiB`**（`869,424 B`，48 页） | **不需要（纯 CPU）** | **亚 850 KiB** 单文件（比 `bob v1.3.1` 小 **`29.6%`**、比 `sculta v0.5.1` 小 **`6.38×`**）· 参数化 CAD + 流形保护 `f64` CSG + Bishop 标架 `tube()`/`pipe()` + 凹多边形倒角 `extrude2d()` + DFM 3D 打印质检 + `Bary-Pipe` DSL + **多核 `CpuTlas` SAH-BVH2 CPU 路径追踪器**（Heitz GGX VNDF、面积光 MIS、QMC 光源分层、自适应采样、Tent AA、Blender 5.3.1 AgX）+ **ISO STEP AP214** / STL / 3MF / GLB / OBJ / **自动 Ø 孔径与分度圆 PCD 四视图 SVG 蓝图** + Slim 5 工具 MCP | Docker 容器、CI/CD、无显卡服务器、3D 打印、工业 CAD（`STEP`）、极致轻量 AI Agent |
| *`bob v1.3.1`（竞品参照）* | *`1.18 MiB`*（`1,235,072 B`） | *Metal / CPU* | *`.pipe` 程序化建模与 GPU 预览（无 STEP、无 DFM 质检、无 PCD 蓝图）* | *轻量级竞品参照* |
| **`bary`** *（正式版，默认）* | **`3.67 MiB`**（`3,853,232 B`） | **Metal / Vulkan / DX12** *（懒初始化 + CPU 回退）* | 依然比 `sculta v0.5.1` 小 **`30.5%`** 且零运行时依赖 · 78 全量 / 5 工具默认 MCP（Deflate 压缩目录与 WGSL）+ **WGSL Compute GPU 路径追踪器**（15 层深度 SAH TLAS + 48B 热冷 SoA + 36 深度统一栈 TLAS/BLAS、单遍透明阴影、O(1) Walker-Vose 别名表、实例轮廓自适应采样、**无偏时空 ReSTIR DI**、M=8 Equi-Angular 体积雾、256×128 面积平均 HDRI/天空 CDF MIS、完整 glTF 2.0 骨骼蒙皮与 KHR 光学扩展、**5×5 SVGF**、线性显示域 **Blender 5.3.1 AgX**、Float32 OpenEXR / `.npy` 6-AOV、OpenUSD、`.barys` v3） | **Claude Code、Cursor、Codex、Antigravity**、AI 世界模型数据集、无头渲染农场 |
| *`sculta v0.5.1`（竞品参照）* | *`5.29 MiB`*（`5,547,664 B`） | *不需要* | *平涂光栅 CAD 预览与质检（无路径追踪、无 GPU、独立 MCP 另占 `+5.10 MiB`）* | *CAD 竞品参照* |
| **`bary-pro`** *（专业版）* | **`53.05 MiB`** *（主程序 `6.37 MiB` + OIDN）* | **Metal / Vulkan / DX12** | 包含 `bary` 全部能力 **+ 自包含打包 Apache-2.0 Intel OpenImageDenoise 2.5.1**（分辨率缓存 Metal/CPU 缓冲区、Apple Silicon 统一内存零拷贝、`cleanAux = true`、96-SPP 抗锯齿反照率/法线持续细化、未截断 HDR 输入） | 在高达 **873 万面**的 Blender 官方场景与动画上实现比肩 Cycles 的画质与 **`1.1×–14.9×`** 速度领跑 |
| *Blender 5.3.1（参照）* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *传统桌面 DCC 套件（约为 `bary-pro` 的 24.5 倍、`bary` 的 354 倍、**`bary-lite` 的 `1,568` 倍**）* | *传统桌面 DCC 制作* |

---

## 10 秒零摩擦极速上手

### 一键安装三档预编译二进制（macOS Apple Silicon & Linux x86_64）

```bash
# 默认安装 bary（3.67 MiB 零依赖 GPU 光追 + Slim MCP）
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# 或按需选择极速轻量版 / 电影专业版 / 全套三档：
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite   # 849 KiB 纯 CPU CAD + CPU 光追 + STEP
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro    # 53 MiB 自包含专业版 + Apache-2.0 OIDN 2.5
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all    # 安装全部三档
```

### 一行接入 Claude Code / Cursor / Antigravity

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
# 或接入 849 KiB 纯 CPU 极速版：
claude mcp add bary-lite -- ~/.local/bin/bary-lite mcp
```

*（默认 Slim MCP 仅暴露 5 个高频工具，`< 720` Tokens；`bary` / `bary-pro` 传入 `--full-tools` 可展开全部 78 个底层工具。完整配置见 [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json)。）*

---

## `Bary-Pipe`：一行声明式 3D / CAD / 电影渲染管道 DSL

**同一份 `.bary` 脚本**横跨三档原生二进制无缝运行。两套官方示例均通过 `bary-lite eval` 满分质检（**`100 / 100`，`passed: true`，`watertight: true`**）：

```bash
# 849 KiB bary-lite：零 GPU 多核 CPU 路径追踪出图 + ISO STEP AP214 / STL / 3MF / 自动 PCD 工程蓝图！
bary-lite eval examples/cad_bracket.bary
bary-lite render examples/showcase_chronometer.bary -o chronometer_cpu.png --w 960 --h 540 --spp 32
bary-lite export examples/cad_bracket.bary -o servo_flange.step

# 3.67 MiB bary / 53 MiB bary-pro：Metal/Vulkan/DX12 GPU 电影级光追 + ReSTIR DI + OIDN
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

### `bary-lite`（`849 KiB` 亚 850 KiB 单文件）内置多核 CPU 路径追踪实测效果

![bary-lite 849 KiB 多核 CPU 路径追踪：瑞士计时表（左，4.56s）与 5 孔水密 CNC 伺服法兰（右，0.76s）](./docs/assets/v3_bary_lite_cpu_pt.png)

*由 `849.05 KiB` 纯 CPU `bary-lite` 独立渲染（`960×540 @ 32 SPP` — Heitz GGX VNDF、面积光 MIS、QMC 分层光源、自适应采样、Tent AA、3 阶并行 À-Trous 降噪与 Blender 5.3.1 AgX）。两套示例在 `bary-lite eval` 中均为 **`100 / 100` 满分水密**（计时表 `4.56 s` · 伺服法兰 `0.76 s`）。*

---

## 同机四引擎权威 A/B 对标（Apple M5 Metal GPU）

全部 **53 套对比图 + 10 套对比视频** 均在同一台 **Apple M5（10 核 Metal GPU，macOS arm64）** 上以 `1280×720` 分辨率、完全相同几何体/相机/近裁面/移轴镜头以及 Blender 5.3.1 标定 **AgX Punchy** 执行。完整 53 图列表与 19 张内嵌高清对比图见 [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md) 与 [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md)。

### 全品类代表场景实测总览（`1280×720 @ 96 SPP`）

| 对标场景与开源出处 | 几何规模与核心光学 | **Blender 5.3.1 Cycles（`~1.3 GiB`）** | **`bary-pro` `v2.4.47`（`53 MiB`）** | **实测提速与光学精度** |
| :--- | :--- | ---: | ---: | :--- |
| **26 套 Khronos + Poly Haven 写实资产** | 金属、玻璃、色散、Beer-Lambert、各向异性、彩虹薄膜、天鹅绒、骨骼蒙皮 | `2.46–8.25 s` | **`0.45–1.64 s`** | **平均 `38.45 dB` PSNR · `0.9895` SSIM** · **快 `2.5×–12.4×`**（峰值 `43.42 dB` / `0.9960`） |
| **Khronos `ABeautifulGame`** *（国际象棋）* | **1,498,828 面** · 水晶、木纹、大理石、4K PBR | `8.25 s` | **`0.67 s`** | **快 `12.40×`** · **`39.64 dB` PSNR** · **`0.9903` SSIM** |
| **Blender 官方 `BMW27`** *（Mike Pan）* | **699,578 面** · 能量守恒金属清漆、车灯、棚拍地面 | `7.65 s` | **`4.25 s`** | **快 `1.80×`** · **`31.07 dB` PSNR** · **`0.9774` SSIM** |
| **Blender 3.3 官方启动页** *（岛屿要塞城）* | **8,727,929 面** · 854 实例、1 GiB Metal 显存 | `23.18 s` | **`20.75 s`** | **873 万面超大场景快于 Blender Cycles `1.12×`！** |
| **Blender 官方 `Classroom`** *（C. Seux）* | **604,794 面** · 1,222 实例、10 光源、ReSTIR DI | `8.75 s` | **`7.77 s`** | **快于 Blender Cycles `1.13×`** |
| **Blender 官方 `Barcelona Pavilion`** | **145,459 面** · 经典建筑日光与泳池室内 | `6.68 s` | **`4.99 s`** | **快 `1.34×`** · **`24.85 dB` PSNR** · **`0.9158` SSIM** |
| **黄金时刻现代玻璃泳池别墅** | 6.08 万面 · 1:1 Nishita 太阳 + 大面积玻璃 + 毛细水波 | `22.36 s` | **`5.35 s`** | **快 `4.18×`** · **`22.45 dB` PSNR**（较 v2.4.0 `+2.49 dB`）· **`0.8231` SSIM** |
| **雨夜霓虹超跑隧道** | 2.60 万面 · M=8 Equi-Angular 体积雾 + 32 霓虹灯 + 湿沥青 | `16.98 s` | **`4.85 s`** | **快 `3.50×`** · **`21.03 dB` PSNR**（较 v2.4.0 `+1.34 dB`）· **`0.8321` SSIM** |
| **`bob` v1.3.1 官方套件** *（8 套 `.pipe`）* | `v8_engine`、`gear_train`、`camera_lens`、`bicycle` 等 | `1.31–3.14 s` | **`88–964 ms`**（`lite` **`21–415 ms`**） | **快 Cycles `3.26×–14.91×`** · `bary-lite` 纯 CPU 8/8 全部快于 `bob` GPU！ |
| **`sculta` v0.5.1 官方套件** *（4 CAD + PCD）* | `flange72`、`hinge`、`mill_slots_bores`、`bracket_agent` | `1.55–1.87 s` | **`246–280 ms`**（`lite` **`61–89 ms`**） | **快 Cycles `6.09×–7.17×`** · `849 KiB` 单文件全含光追 + 自动 Ø/PCD SVG |

### 精选并排实测视觉验收图 *（完整 53 套图集 → [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md)）*

![Blender 官方 BMW27（699,578 面）：左 Bary Pro（4.25s，快 1.80×，31.07 dB / 0.9774 SSIM）vs 右 Blender 5.3.1 Cycles（7.65s）](./docs/assets/showcase_v24/plates/37_official_bmw27.webp)

![Blender 3.3 官方启动页岛屿要塞城（873 万面，854 实例）：左 Bary Pro（20.75s，快 1.12×）vs 右 Blender 5.3.1 Cycles（23.18s）](./docs/assets/showcase_v24/plates/31_blender_splash_33.webp)

![Blender 官方 Lone Monk 建筑场景（169 万面，1,615 实例，物理 near=1.12 与移轴 shift_y=0.071）：左 Bary Pro vs 右 Blender 5.3.1 Cycles](./docs/assets/showcase_v24/plates/32_blender_lone_monk.webp)

![黄金时刻玻璃泳池别墅：左 Bary Pro（5.35s，快 4.18×，22.45 dB）vs 右 Blender 5.3.1 Cycles（22.36s）](./docs/assets/showcase_v24/plates/38_cinema_villa_poolside.webp)

![雨夜霓虹超跑隧道：左 Bary Pro（4.85s，快 3.50×，21.03 dB）vs 右 Blender 5.3.1 Cycles（16.98s）](./docs/assets/showcase_v24/plates/39_cinema_hypercar.webp)

![四引擎同台对决 Bob 官方 v8_engine.pipe：Bob v1.3.1 vs bary-lite 849 KiB vs bary-pro vs Blender 5.3.1](./docs/assets/showcase_v24/plates/41_bob_v8_engine.webp)

![原生 Bary-Pipe 7 亏格水密螺栓法兰 + 自动 Ø1.360 m 分度圆 PCD 蓝图 + 四引擎对比](./docs/assets/showcase_v24/plates/53_bary_pipe_flange_pcd_blueprint.webp)

---

## 核心技术突破

1. **电影级 GPU Compute 路径追踪器（`wgpu` WGSL Compute）**：
   - **极限 Metal/Vulkan/DX12 硬件吞吐**：15 层深度 16-Bin/精确扫描 SAH TLAS + **48B 热冷分离 SoA 三角缓冲** + **36 深度单循环统一栈 TLAS/BLAS** 遍历 + `std::thread::scope` 多核并行 BLAS（冷构建提速 `4×`）、**单遍 Any-Hit 透明阴影遍历**、实例打包不透明标志位、O(1) Walker-Vose 别名表光源与**实例轮廓自适应采样**。
   - **完整 glTF 2.0 与 Blender 5.3.1 光学对齐**：线性显示域 **Blender 5.3.1 OCIO AgX**（RMSE 仅 `0.0118`）、`20 µm` 尺度自适应 `offset_ray`、完整 `KHR_materials_volume`（状态化 Beer-Lambert 介质吸收）、`KHR_materials_dispersion`（循环 RGB 分层色散）、`KHR_materials_anisotropy`（UV 切线纹理/旋转）、`KHR_materials_iridescence`（Belcour-Barla 薄膜干涉）、`KHR_materials_specular` + Kutz F82-Tint、`KHR_materials_sheen`、`KHR_lights_punctual`、`EXT_mesh_gpu_instancing`、完整**骨骼蒙皮 LBS 与动态 `anim_time` 动画播放**、色度 `sss_radius` 随机游走次表面散射、**物理相机近裁面 `near`/`far` 与建筑移轴 `shift_x`/`shift_y`**、**无偏时空 ReSTIR DI**、M=8 Equi-Angular 体积雾 RIS 与 256×128 面积平均 HDRI/天空 CDF MIS。
   - **双轨降噪架构**：`bary`（`3.67 MiB`）内置零依赖 **5×5 B3-Spline SVGF + 时序重投影**；`bary-pro`（`53.05 MiB` 自包含包）内置 **Apache-2.0 Intel OpenImageDenoise 2.5.1**（分辨率缓存 Metal/CPU 缓冲、Apple Silicon 统一内存零拷贝、`cleanAux = true`、96-SPP 抗锯齿反照率/法线持续细化）。
2. **亚 850 KiB 零 GPU 纯 Rust CAD + CPU 光追引擎（`bary-lite`，`849 KiB`）**：
   - **多核 `CpuTlas` SAH-BVH2 CPU 路径追踪器**：在 `849.05 KiB` 单文件内集成 Heitz GGX VNDF、面积光 MIS、确定性玻璃菲涅尔、QMC 光源分层、天空/漫反射自适应采样、`std::thread::scope` 工作窃取、并行保高光 À-Trous 降噪与 Blender 5.3.1 AgX。
   - **工业级 CAD、DFM 质检与计量级 SVG 蓝图**：流形保护 `f64` CSG 与 T 型接缝缝合（已通过 7 亏格水密验证）、Bishop 标架 `tube()`/`pipe()` 样条扫掠、凹多边形倒角 `extrude2d()`、Half-Edge 网格算子、5 大机械原生原语（`Lathe`/`SplineLoft`/`InvoluteGear`/`HelicalSpring`/`FacetedBlade`）、确定性 3D 打印/DFM 质检（`eval`），原生导出 **ISO-10303-21 STEP AP214**、水密 **STL**、**3MF** 与 **自动 Ø 孔径/分度圆 PCD 四视图 SVG 工程蓝图**。
3. **AI 原生架构（默认 Slim 5 工具 / 全量 78 MCP 工具 + `Bary-Pipe`）**：
   - Deflate 压缩 MCP 工具目录与 WGSL 着色器、直接强类型 `Bary-Pipe` 派发、多会话 HTTP `SessionPool`、`$alias` 原子 `scene_batch`、CoW 有界撤销栈与 `.barys` v3（保存提速 `53×`）。

---

## 7 Crate 无环 Rust 工作区（144 单元测试 · 零警告）

```text
bary-math     -> SIMD 向量/矩阵/四元数、有限值/TRS 守卫、AABB、Ray、wgpu [0,1] 离轴移轴投影
bary-geo      -> 基础图元、7 大工业 CAD 原语（Lathe/Loft/Gear/Spring/Blade/SweptTube/Extrude2D）、12-Bin SAH BVH2、HalfEdgeMesh、流形保护 f64 CSG、雕刻、几何节点、物理
bary-scene    -> 稳定 ID 防环场景图、Principled BSDF v2 + 完整 KHR PBR 扩展 + 程序材质、骨骼动画、物理近裁面/移轴相机
bary-command  -> 单一命令总线、CoW 快照池、$alias 原子批处理、有界 Undo/Redo、.barys v3 持久化
bary-io       -> STEP AP214、STL、3MF、自动 PCD 四视图 SVG、多核 CpuTlas CPU 光追、纯 Rust PNG、glTF 2.0（蒙皮+KHR光学/灯光/实例化）、OpenUSD、OBJ、OpenEXR/NPY、BarySceneIR v1、Web HTML
bary-render   -> wgpu 4x MSAA PBR 视口、WGSL Compute 电影光追（15 层 SAH TLAS + 48B SoA + 单遍透明阴影 + ReSTIR DI + 自适应采样 + 5x5 SVGF + AgX）、缓存 Apache-2.0 OIDN 2.x 加载器
bary-mcp      -> JSON-RPC 2.0 MCP 服务（默认 Slim 5 工具 / 全量 78 工具）、Bary-Pipe DSL、DFM/3D 打印质检、bary-lite / bary / bary-pro 三档二进制
```

---

## 从源码构建与验证

```bash
# 构建全部三档极致优化 Release 二进制（0 警告）
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --bin bary
RUSTFLAGS="-D warnings" cargo build --release -p bary-mcp --features pro --bin bary-pro

# 打包 < 100 MB 自包含 bary-pro（自动打包 Apache-2.0 OIDN 动态库并修正 @loader_path）
./scripts/package_pro.sh

# 运行全量测试与双档 Clippy（144 单元测试，0 警告）
cargo test --workspace --lib --features bary-render/oidn
cargo clippy --workspace --all-targets -- -D warnings -A clippy::chunks_exact_to_as_chunks
cargo clippy -p bary-mcp --no-default-features --bin bary-lite -- -D warnings -A clippy::chunks_exact_to_as_chunks
```

---

## 开源许可

本仓库所有 crate（包括 `bary-render` GPU 路径追踪器与 `bary-pro` Apache-2.0 Intel OpenImageDenoise 集成）统一采用 **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** 双许可：无 copyleft、无 CLA、开源 crate 不做功能阉割。详见 [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md)。
