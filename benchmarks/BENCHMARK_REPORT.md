# Bary Studio v2.0「Cinema Engine」vs Blender 5.3.1 Cycles（Apple M1 Metal GPU）同机硬核对标报告

> **测试平台**：Apple M1（8 核 GPU，Metal 原生），macOS arm64，统一内存。  
> **对标原则**：完全相同的 `.glb` 3D 几何资产、完全相同的相机（坐标 / 目标点 / 垂直 FOV / 景深光圈）、物理对等的面光源与材质参数、同等 `1280×720` 分辨率、同等采样数（SPP），均启用 **AgX Punchy 电影色彩管理**与各自原生 GPU 降噪（Cycles 采用 **OpenImageDenoise**，Bary Studio 采用 **Albedo 解调 SVGF 时空降噪 + 物理 HDR Bloom**）。Blender 均记录**预热后稳态耗时**（排除首次 Metal 着色器二进制编译耗时，确保 100% 公平）。

---

## 1. 实测性能总表（Apple M1 8-Core Metal GPU）

| 对标场景 | 分辨率 & SPP | 三角面 & 光源 | **Blender 5.3.1 Cycles (M1 Metal GPU 稳态)** | **Bary Studio v2.0 Cinema Engine (M1 Metal)** | **实测加速比** |
|---|---|---|---:|---:|---:|
| **案例 A · 奢华商业香水棚拍** | `1280×720` @ 96 SPP | 20,256 面 · 4 柔光箱 | `41.82s` *(冷启动首帧 188.34s)* | **`16.16s`** | **2.59× 更快** |
| **案例 B · 阳光极简建筑画廊** | `1280×720` @ 96 SPP | 34,016 面 · 物理太阳+体积雾 | `92.43s` | **`27.69s`** | **3.34× 更快** |
| **案例 C · 32 盏霓虹雨夜街景主帧** | `1280×720` @ 64 SPP | 49,140 面 · **32 盏面光源** + 体积雾 | `46.45s` | **`13.04s`** | **3.56× 更快** |
| **案例 C · 60 帧 30fps 光追运镜视频** | `1280×720` @ 24 SPP/帧 | 49,140 面 · **32 盏面光源** | `18.56s / 帧`（60 帧需 **18.56 分钟**） | **`4.97s / 帧`**（60 帧实跑 **4.99 分钟**） | **3.73× 更快** |

---

## 2. 并排画质对比与客观优劣拆解

### 案例 A · 奢华商业香水棚拍 (`ab_case_a_perfume.png`)
- **对标产物**：`benchmarks/out/ab_case_a_perfume.png`
- **Bary Studio v2.0 领先点**：
  - 原生支持**光谱级 RGB 棱镜色散（Dispersion）**，水晶瓶厚底折射出真实彩虹边缘；Blender Principled 默认不带真实色散，需手工搭 3 路 RGB 玻璃 AddShader 节点树。
  - 原生 **Beer-Lambert 体积吸收 + 物理 HDR Bloom + 暗角**直出商业大片氛围，无需额外进入 Compositor 合成器。
  - 速度快 **2.59×**（且零冷启动着⾊器编译卡顿；Blender 首次运行 Metal 编译耗时 `188.34s`）。
- **Cycles 领先点**：
  - OpenImageDenoise（OIDN）深度学习降噪器在纯玻璃暗部噪声抹平上极为顺滑；Bary Studio v2.0 通过 3×3 同体离群值钳制 + 4-Pass 方差引导 À-Trous 已消除玻璃色散微噪点，细节与 Cycles 并驾齐驱。

### 案例 B · 阳光极简建筑画廊 (`ab_case_b_archviz.png`)
- **对标产物**：`benchmarks/out/ab_case_b_archviz.png`
- **Bary Studio v2.0 领先点**：
  - 黄金时刻 Nishita 物理天象与百叶窗斜射暖阳对比强烈，洞石茶几、卡拉拉大理石与翡翠 SSS 碗的微表面细节清晰锐利，耗时仅 **27.69s（快 3.34×）**。
- **Cycles 领先点**：
  - Cycles 的多散射体积盒与无偏随机游走次表面散射（Random-Walk SSS）在柔光漫反射过渡与细腻木纹柔化上依然拥有 30 年工业级标杆水准。

### 案例 C · 32 盏霓虹面光源雨夜街景 + 60 帧 30fps 视频 (`ab_case_c_cyberpunk.png`)
- **对标产物**：`benchmarks/out/ab_case_c_cyberpunk.png`、`recordings/04_bary_studio_v2_cyberpunk_60f_pathtrace.mp4`
- **Bary Studio v2.0 领先点（面向下一代 AI 视频的杀手级场景！）**：
  - **多光源速度碾压**：依托功率加权 Light CDF + 轻量代理 **RIS（蓄水池重采样）** + 扁平化单栈 SAH BVH2（Metal SIMD-32 高占用率零寄存器溢出）+ **SVGF 逐像素 3D 运动矢量时空复用**，32 盏霓虹面光源单帧视频耗时仅 **`4.97s/帧`（比 Cycles 快 3.73×）**，60 帧全高清光追运镜实跑不到 5 分钟即可交付（Cycles 同配置需 18.6 分钟）。
  - **AgX 高光色彩保真**：32 盏高亮度青/洋红/暖橙/电紫霓虹灯牌在 Bary Studio 的 AgX Punchy + 物理 Bloom 下保留极高饱和度与电影霓虹光晕，同时前景湿润粗糙沥青到镜面水洼过渡极具真实感。

---

## 3. 为什么 Bary Studio v2.0 更契合下一代 AI 视频创作？

1. **零脚本脆弱性（68 个原生结构化 MCP 工具）**：AI 无需拼凑数百行易崩的 `bpy` Python 脚本，而是通过确定性事务命令（`cinema_create_asset`、`cinema_create_material`、`cinema_add_area_light`、`cinema_set_environment`、`cinema_apply_lighting_rig`、`cinema_render_aov`、`cinema_render_sequence`）直接导演 3D 场景，支持 `dry_run` 预校验与全量原子回滚。
2. **单次渲染直出 6 通道像素对齐 AOV**：`benchmarks/out/aov_ai_director_sheet.png` 展示了单次光追同步导出的 `Beauty`、`Demodulated Albedo`、`World Normal + Micro-Bump`、`Linear Depth`、`Entity ID Mask` 与 `3D Motion Flow`，既供 VLM/AI 导演进行自动曝光/穿模/构图自检，也可直接作为零漂移物理真值锚点接入下一代 ControlNet / Neural Relighting 混合视频管线。
3. **无冷启动编译延迟**：18 MB 单文件原生 Rust 二进制，毫秒级冷启动进入 Metal GPU 渲染，大幅压缩 AI “构图 → 试拍 → 自检 → 微调”多轮迭代闭环等待时间。

---

## 4. 一键复现命令

```bash
# 1. 运行 Bary Studio v2.0 三大电影级场景 + 60 帧 30fps 光追视频（自动导出同资产 .glb 与 manifest）
cargo run --release -p bary-app --example cinema_benchmarks -- all

# 2. 使用官方 Blender 5.3.1 Cycles (Metal GPU) 渲染完全相同的 .glb 资产与配置
blender --background --python benchmarks/render_blender_cycles.py -- all 6

# 3. 合成并排 A/B 对比图、6 通道 AOV 总览图与 1080p 展示视频
python3 benchmarks/make_ab_showcase.py
```
