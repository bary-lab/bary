# Bary Studio v2.0「Cinema Engine」技术架构规范

> **目标**：把 Bary Studio 从 v0.1 原型全面进化为面向**下一代 AI 电影级视频生成**的原生 GPU 光追渲染引擎——在画质上真正对标并局部超越 Blender Cycles（Metal GPU），在多光源与连续帧视频渲染速度上实现数量级领先，并在同一台 Apple Silicon 机器上以相同 3D 资产与物理参数和官方 Blender Cycles 进行透明的 A/B 硬核实测。

---

## 1. 核心架构升级总览

### 1.1 两级 GPU 光追加速结构（TLAS + BLAS）与逐像素 3D 运动矢量
- **BLAS 缓存**：每个 `MeshId` 仅在局部空间构建一次 SAH Linear BVH2，缓存在 GPU `StorageBuffer` 中，物体运动或相机移动时零重建开销。
- **TLAS + 实例变换缓冲**：每个可见实体打包为 `GpuInstance`（当前帧 `local_to_world` / `world_to_local` + 上一帧 `prev_local_to_world` + `blas_node_offset` + `blas_tri_offset` + `mat_idx` + `entity_id`）。
- **收益**：
  1. 视频动画帧间准备时间从数十毫秒降至 `< 0.2 ms`；
  2. 逐像素精确计算 3D 屏幕空间 **Motion Vectors**（同时包含相机运动与刚体/动画物体运动），驱动 **SVGF 时空复用**；
  3. 支持 **180° 物理快门 3D 运动模糊**（每条光线按时间随机采样 `t ∈ [0, shutter_angle]` 对相机与实例做矩阵插值）；
  4. 提供物体局部坐标 `local_pos`，使 3D 程序化微表面贴图随运动物体完美贴合不漂移。

### 1.2 电影级物理光传输（NEE + MIS + ReSTIR DI + 体积光）
- **物理光源体系**：新增 `RectArea`（摄影棚柔光箱 / 窗户面光 / 霓虹灯牌）与 `DiskArea`（圆盘柔光），支持 `size`、`up`、`spread_deg` 与 `visible_to_camera`（使柔光箱/灯带直接出现在镜头与镜面反射中）。
- **功率加权 Light CDF + Veach 平衡启发式 MIS**：光线直接命中面光源/天空与 NEE 显式采样的权重严格满足多重重要性采样，消除高光噪点与能量翻倍。
- **ReSTIR DI（时空直接光蓄水池重采样）**：
  - 面向多光源电影场景（如 30+ 盏霓虹灯的赛博雨夜）：每像素流式评估 `M = 16` 个功率加权候选光源，选出贡献最高的单一目标光源再发阴影射线；
  - 跨帧 **Temporal Reservoir Reuse**（借助 Motion Vectors 复用上一帧蓄水池，`M` 上限钳制防偏置）+ **Spatial Reservoir Reuse**（邻域法线/深度一致性校验合并），让 30~100 盏面光源的复杂夜景在低 SPP 下极速收敛。
- **物理大气天空与 HDRI**：
  - 内置 **Nishita 物理大气散射模型**（瑞利 + 米氏散射 + 臭氧吸收，支持太阳高度角、方位角、浑浊度，一键黄金时刻 / 蓝调时刻 / 正午晴空）；
  - 内置 **Studio Softbox Dome** 与 **Night City Glow** 专业环境模型，并支持加载外部 `.hdr`（Radiance RGBE）全景贴图 + 2D CDF 重要性采样。
- **异质体积雾与丁达尔光柱（Volumetric God Rays）**：
  - 支持高度指数衰减参与介质 + **Henyey-Greenstein 相函数**（前向散射 `g ∈ [-0.9, 0.9]`），在主光与面光源照射下产生真实的建筑穿窗丁达尔光柱与雨夜霓虹薄雾。

### 1.3 完整 GPU 端 Principled BSDF v2 与无限分辨率 3D 微表面材质
- **VNDF GGX（Heitz 2018 可见法线分布重要性采样）**：显著降低掠射角高光方差（对齐 Blender Cycles 4.x 核心采样器）。
- **物理扩展层**：
  - **次表面散射（SSS）**：`subsurface` + `subsurface_radius` + `subsurface_color`，模拟玉石、蜡质、大理石、树叶与皮肤的柔和透光；
  - **Beer-Lambert 液体/玻璃体积吸收 + RGB 色散（Dispersion）**：光线穿过玻璃/香水液/水晶内部按路径长度指数衰减，并按 R/G/B 折射率差产生真实棱镜色散边缘；
  - **各向异性拉丝金属（Anisotropic GGX）**：精准还原奢侈品腕表、拉丝钛金属、金属环的定向高光拉丝；
  - **织物 Sheen（Charlie/Ashikhmin）**：天鹅绒、亚麻、丝绸的掠射绒光；
  - **GPU 原生 3D 程序化微表面（含解析法线微凹凸 + 粗糙度变化）**：`MarbleVeins`、`OakWood`、`BrushedMetal`、`WetAsphalt`（雨后水洼镜面反射 + 粗糙沥青颗粒）、`PlasterStucco`、`FabricWeave`、`MicroScratches`；同时兼容贴图采样，并可 1:1 映射为 Blender Principled Shader 节点。

### 1.4 SVGF 时空联合降噪 + AgX 电影色彩科学 + 物理镜头光学
- **反照率解调（Albedo Demodulation）**：降噪前剥离 `albedo` 与 `emission`，仅对纯净光照辐照度执行滤波，降噪后再无损乘回高清 `albedo` 并叠加 `emission`——彻底根除“糊纹理”与“发光体白晕”。
- **SVGF Temporal Reprojection + Variance-Guided 4-Pass À-Trous (`step = 1, 2, 4, 8`)**：
  - 利用精确 Motion Vectors 与法线/深度/EntityID 遮挡检验跨帧累积光照与亮度二阶矩方差；
  - 视频序列中单帧 16~32 SPP 即可获得匹敌传统 256 SPP 的平滑画质与帧间零闪烁。
- **电影级后处理管线 (`postprocess.wgsl`)**：
  - 物理阈值 **HDR Bloom / Glare**（可分离多半径高斯辉光）；
  - 精确 **AgX 电影色彩管理（AgX Base / AgX Punchy）**（Inset 矩阵 → Log2 编码 → 6 阶 Sigmoid → Outset 矩阵 → Punchy 对比曲线），还原电影胶片高光滚落；
  - 多边形光圈散景（Hex/Octagon **Bokeh**）、细微镜头色差、暗角、胶片颗粒。

### 1.5 AI 电影导演 MCP 协议与多通道 AOV 管线
新增高层语义 MCP 工具（总计 70+ 工具），彻底告别手写脆弱 `bpy` 脚本：
- `cinema_set_environment`：一键切换 Nishita 物理天象、体积雾、AgX 色彩与镜头光学参数；
- `cinema_add_area_light` / `cinema_apply_lighting_rig`：一键搭建棚拍三点柔光箱 / 伦勃朗光 / 黄金穿窗光 / 霓虹灯阵；
- `cinema_create_material`：一键创建带 GPU 3D 微表面、SSS、色散、Beer-Lambert 吸收的电影级材质；
- `cinema_create_asset`：生成高精度倒角/多层结构资产（奢华香水瓶、建筑窗墙与百叶、雨夜霓虹街景楼宇、棱纹柱台等）；
- `cinema_render_aov`：单次光追同步导出 `Beauty + Albedo + Normal + Depth + MotionVector + EntityMask` 全套 AOV 与曝光/构图视觉诊断；
- `cinema_render_sequence`：启用 TLAS + ReSTIR + SVGF 时空复用直接渲染 30fps 电影级视频帧序列。

---

## 2. Blender 5.3 Cycles (Metal GPU) 真机同场景硬核对标计划

所有对标在当前 **Apple M1 (8-core GPU, Metal)** 上使用完全相同的 3D `.glb` 几何资产、相同相机（机位/焦距/景深）与物理对等灯光/材质参数执行：

1. **案例 A · 奢华商业香水棚拍（Luxury Perfume Studio）**
   - 考核项：双层厚壁水晶瓶折射 + 琥珀色液体 Beer-Lambert 吸收 + 棱镜色散 + 拉丝黄金喷头 + 3 盏渐变柔光箱倒影 + 浅景深散景 + AgX 色彩。
2. **案例 B · 阳光极简建筑画廊（Sunlit Minimalist ArchViz Interior）**
   - 考核项：Nishita 黄金时刻斜射阳光 + 穿窗丁达尔体积光柱 + 多重间接 GI 反弹 + 橡木地板/威尼斯灰泥/大理石台/翡翠 SSS 碗的微表面纹理保留。
3. **案例 C · 32 盏霓虹面光源雨夜运镜大片（Rainy Cyberpunk Alley · 60 帧 30fps 视频）**
   - 考核项：32 盏彩色霓虹 `RectArea` 面光源 + 湿润沥青积水倒影 + 体积雾 + 镜头推进 3D 运动模糊 + **ReSTIR + SVGF 视频渲染速度与零闪烁正面硬刚 Blender Cycles Metal**！
