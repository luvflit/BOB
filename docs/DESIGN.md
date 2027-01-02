# BOB · 网易云音乐播放器设计文档

> **版本**：v1.3（M0–M3 验收记录 + 登录/布局修复 + 视觉精致度打磨）
> **日期**：2027-01-02
> **状态**：M0–M3 全部完成；扫码登录增加 EAPI 客户端通道与手动导入 Cookie 兜底；窗口支持最大化/缩放自适应与自绘玻璃标题栏；完成第一轮视觉精致度提升（统一图标、三字重字体、对比度、右侧面板/播放坞/卡片重排、hover 反馈）
> **项目名**：BOB
> **视觉主题**：声波星云 / Sonic Nebula

---

## 1. 项目概述

### 1.1 一句话定位

**BOB 是一个用 Rust 编写、基于 Bevy 渲染的桌面网易云音乐播放器：把正在播放的歌变成一颗悬浮在深空里的声波星球，玻璃面板只是浮在星球上方的仪表。**

### 1.2 设计主张

- **以玻璃为界面材质，以实时着色器为视觉主角。**
- 不照搬 Apple Liquid Glass。保留它的材质逻辑（背景模糊、边缘折射、高光、圆角 SDF），但把“绚烂感”交给 Bevy 擅长的 GPU 渲染：
  - 专辑封面取色驱动的流动极光
  - 随音频频谱呼吸的声波星环
  - 封面星球、粒子、Bloom 后处理
  - 真实采样背景的模糊 + 折射 + 轻微色散玻璃控件
- **每首歌都有自己的颜色和呼吸节奏。**
- **纯 Rust 工程**：不使用 Node.js、npm、WebView 或内嵌网页。

### 1.3 范围

**做（核心范围）**

- 发现页：推荐歌单、新歌速递、热门搜索
- 搜索：搜索歌曲、搜索歌单、播放全部、加入队列
- 歌单详情：封面、创建者、曲目列表、播放全部
- 正在播放：大封面星球、同步歌词、进度拖动、音量、上一首/下一首、随机/循环
- 播放队列：查看、跳转、移除、清空
- 音乐库：我喜欢的音乐（本地）、最近播放、扫码登录后的网易云歌单
- 扫码登录：二维码生成、状态轮询、Cookie 保存、账号展示、退出登录
- 持久化：红心、最近播放、队列、音量、播放模式、舞台模式、登录 Cookie
- 三种舞台模式：星云（默认）、黑胶、极光
- 错误、加载、空状态与 Toast 提示

**不做（非目标）**

- 不引入 Node.js / npm / 任何 Node 运行时
- 不内嵌网页视图（WebView）
- 不做评论、电台、MV、K 歌、云盘、听歌识曲
- 不做第三方“灰色音源”解锁或绕过版权限制
- 不首发支持 Windows / macOS（代码尽量保持跨平台，但验收以 Linux Wayland 为准）
- 不提供移动端布局

---

## 2. 已确认决策

| # | 决策点 | 结论 | 理由 |
|---|---|---|---|
| D1 | 开发语言 | **Rust** | 用户要求 |
| D2 | 渲染与 UI | **Bevy 0.20.1**，纯原生 | 用户希望用 Bevy 获得更绚烂的效果；Bevy 可做玻璃/折射/频谱/粒子/后处理 |
| D3 | 显示服务器 | **Wayland 原生优先** | 当前用户会话为 KDE Wayland；不写死任何 X11 依赖，X11 仅作为回退 |
| D4 | 音乐数据来源 | **直接调用网易云官方 REST 接口** | 实测核心接口均可用；不需要任何 Node.js 服务 |
| D5 | 第三方 Node 项目 | **不引入，已从工作区移除** | 用户明确要求项目中不能有任何 Node.js 相关内容 |
| D6 | 视觉方向 | **Liquid Glass 作为 UI 底座 + “声波星云”舞台** | 比单纯玻璃拟态更有辨识度，也更能发挥 Bevy |
| D7 | 默认舞台模式 | **星云**，另提供黑胶、极光 | 默认最完整，另外两种增强表现力 |
| D8 | 音频播放 | **rodio 0.23**（Bevy 外的独立音频线程） | 需要采样级 PCM 访问来做真实 FFT；Bevy 自带音频不暴露 PCM |
| D9 | 数据源抽象 | `MusicSource` trait，首个实现 `NeteaseSource` | 便于测试和未来替换，但默认只使用官方接口 |
| D10 | 界面语言 | **简体中文** | 目标用户为中文用户 |
| D11 | 登录方式 | **网易云 App 扫码登录**；Cookie 保存于 `session.json`（0600） | 不需要密码，官方接口直接返回 Cookie |
| D12 | 本地持久化 | `state.json` + `session.json`；变化后 0.8 秒防抖写入，退出时再写一次 | 重启后恢复红心、最近播放、队列、音量、舞台模式与登录态 |
| D13 | 可访问性 | 侧边栏「降低动态效果」开关：动画时间放慢到 20%，频谱驱动减弱到静态低值 | 减少动态视觉刺激 |
| D14 | 红心同步 | **仅本地收藏**；不实现 weapi 红心写回（M3 可选项，未做） | 避免引入额外加密与账号写操作风险 |
| D15 | 扫码登录通道 | **EAPI 客户端通道（interfacepc.music.163.com）优先，旧 API 表单回退**；二维码 URL 带 `chainId` | 旧裸表单容易被网易云登录风控（-462 / -460 / 8810 / 8821）拦截 |
| D16 | 登录兜底 | 弹窗内提供 **手动导入 Cookie** 输入框（可粘贴 `MUSIC_U=...; __csrf=...` 或 `Cookie:` 串） | 扫码被风控时仍可登录，不必修改代码或依赖第三方服务 |
| D17 | 图标体系 | **统一 PNG 矢量风格图标**（`assets/icons/`，64×64 白色透明底，`ImageNode.color` 着色，`IconLibrary` 管理） | 不再用 `发/搜/播/库/|◀/▶|/≡/♥` 等文字字符当图标 |
| D18 | 字体与对比度 | Noto Sans CJK SC **Regular / Medium / Bold** 三字重；次级文字 72%、辅助文字 58%、弱提示 44% 不透明度 | 建立更清晰的字重层级，并让辅助文字达到约 4.87:1 对比度 |
| D19 | 交互反馈 | 导航、账号卡片、播放坞控制、模式按钮、列表行、标题栏按钮统一 hover 背景反馈 | 让界面在鼠标交互时有可见响应 |

---

## 3. 方案对比与决策记录

| 方案 | 视觉上限 | UI / 文本 / 输入成熟度 | 工作量 | 结论 |
|---|---|---|---|---|
| **A. 纯 Bevy 0.20.1 + rodio + 官方 REST** | **最高**：连续着色器、真实背景模糊/折射/色散、Bloom、粒子、真实频谱 | 中：文本输入、滚动、列表控件需要自行打磨 | 大 | **采用** |
| B. Bevy 舞台 + WebView 外壳 | 高，但界面与舞台割裂 | 高 | 中高，IPC 与层叠复杂 | 不采用 |
| C. Tauri + 网页 CSS 玻璃 | 中：主要是 `backdrop-filter` 和渐变，难以做连续流体与色散 | 最高 | 小 | 不采用（仅作为历史备选） |
| D. Bevy + 第三方 API 项目（含 Node.js） | 高 | 中 | 中 | **不采用**；用户要求纯 Rust，不引入 Node.js |

**结论：方案 A。**

补充说明：

- Bevy 0.20.1 稳定版**没有内置 UI 背景模糊**。官方 issue [#24411](https://github.com/bevyengine/bevy/issues/24411) 与 PR [#24609](https://github.com/bevyengine/bevy/pull/24609) 在推进 Box / Gaussian / Kawase / Bokeh 模糊，但当前不能依赖。
- 因此 BOB 自带一个最小化的 `backdrop` 模块（预 UI 两级离屏降采样模糊：1/5 与 1/10 分辨率，玻璃材质做 5-tap 采样；这是 Dual-Kawase 的轻量近似），并在材质中自行实现折射、色散与高光。
- 参考实现：[`vut` 的 GlassUiMaterial](https://docs.rs/vut/latest/vut/surfaces/glass/index.html)、[`bevy_wings_ui_shaders`](https://docs.rs/bevy_wings_ui_shaders/latest/bevy_wings_ui_shaders/)、[`dekuraan/bava`](https://github.com/dekuraan/bava)。

---

## 4. 视觉设计

### 4.1 主题：「声波星云 / Sonic Nebula」

- 深空墨蓝背景之上，流动的极光随当前歌曲的封面颜色变化。
- 中央是一颗“BOB 星球”：专辑封面被嵌入一个带边缘折射、色散与高光的发光体。
- 星球外圈为 64 段对数频谱环，真实音频 FFT 驱动。
- 玻璃面板浮在舞台上方，模糊并折射背后的舞台，但不重复模糊其他 UI 面板。

### 4.2 色彩 Token

| Token | 值 | 用途 |
|---|---|---|
| `bg-abyss-0` | `#05070F` | 最深背景 |
| `bg-abyss-1` | `#0B1022` | 背景渐变上界 |
| `accent-ice` | `#8BE9FF` | 主强调、进度条、焦点环 |
| `accent-violet` | `#9B8CFF` | 次强调、频谱上段 |
| `accent-coral` | `#FF8E7A` | 暖色点缀、红心激活 |
| `text-primary` | `#F5F8FF`（92%） | 主要文字 |
| `text-secondary` | `#F5F8FF`（62%） | 次要文字 |
| `text-tertiary` | `#F5F8FF`（40%） | 辅助说明 |
| `glass-tint` | 由封面调色板生成 | 玻璃染色、极光 |
| `glass-rim` | `#FFFFFF`（20%–55%） | 玻璃边缘高光 |

**动态调色板**：从专辑封面提取 5 个主色（降采样至 40×40 后在 Lab/HSL 空间聚类，过滤接近纯黑/纯白的颜色），换歌时用弹簧插值过渡约 600ms。

### 4.3 字体与字阶

| 用途 | 字体 | 字号 / 字重 |
|---|---|---|
| 品牌标题 | Inter / 几何无衬线 | 28 / 800 |
| 页面标题 | Noto Sans SC | 26 / 700 |
| 歌曲标题 | Noto Sans SC | 18 / 600 |
| 正文 / 列表 | Noto Sans SC | 14 / 400–500 |
| 歌词 | Noto Sans SC | 22–28 / 500–700（当前句更大） |
| 时间 / 数字 | Inter | 12–13 / 500（等宽数字） |

中文字体随包携带，确保任何系统都不会出现方块字。

### 4.4 五层视觉结构

| 层 | 内容 | Bevy 实现 | 动效 |
|---|---|---|---|
| **L0 深空极光** | 墨蓝底色、流动极光、星云、暗角、轻微胶片颗粒 | 全屏 `Material2d`；WESL 域扭曲 FBM 噪声 | 随歌曲能量与低音呼吸；换歌平滑过渡配色 |
| **L1 BOB 星球** | 专辑封面位于大圆角 SDF 形体内，带边缘折射、色散、扫光 | `orb.wesl` + 封面纹理 | 鼠标视差、播放脉冲、切歌涟漪与交叉淡入 |
| **L2 声波星环** | 环绕星球的 64 段频谱 / 光环 | `spectrum_ring.wesl` + FFT 频段数据 | 真实频谱驱动，带发光与平滑衰减 |
| **L3 光尘粒子** | 低密度漂浮微粒 | 实例化 2D 粒子（首版 256 个） | 能量越高越活跃；暂停时缓慢沉降 |
| **L4 玻璃 UI** | 侧边导航、正在播放/歌词面板、搜索框、底部播放坞、列表 | 自定义 `GlassMaterial: UiMaterial` | 悬停镜面扫光、点击液态涟漪、切页淡入 |
| **L5 浮层** | 播放队列抽屉、扫码登录弹窗、Toast、加载骨架 | Bevy UI | 自底部/右侧滑入，背景变暗 |

### 4.5 玻璃材质 `GlassMaterial`

材质参数（uniform）：

| 参数 | 含义 | 典型值 |
|---|---|---|
| `tint` | 封面染色 + 基础暗色 | 随封面变化 |
| `blur_lod` | 采样模糊 mip 层级 | 面板 2.0–3.0 |
| `refraction_px` | 边缘折射强度 | 8–18 px |
| `bevel_px` | 折射发生的边缘宽度 | 18–28 px |
| `dispersion` | 边缘 RGB 色散 | 0.004–0.012 |
| `rim_width_px` | 边缘高光宽度 | 1.5–2.5 px |
| `rim_strength` | 边缘高光强度 | 0.25–0.55 |
| `sheen` | 鼠标驱动的镜面扫光 | 0–0.18 |
| `press` | 点击涟漪强度 | 0 → 1 → 0 |

着色步骤：

1. 用 `UiVertexOutput` 中的 `size`、`border_radius_x` 等构造圆角矩形 SDF，得到覆盖率与法线。
2. 在预 UI 模糊纹理中按屏幕坐标采样背景（light 为 1/5 分辨率、heavy 为 1/10 分辨率，按 `viewport.w` 混合）。
3. 在边缘 `bevel` 区域内沿法线反方向偏移采样坐标，实现“向内压缩”的透镜折射。
4. 对 R/B 通道使用不同偏移量制造轻微色散。
5. 混合染色、提高饱和度、叠加左上方向 rim light 与底部内阴影。
6. 加上鼠标位置驱动的扫光与按压高光。

### 4.6 三种舞台模式

| 模式 | 表现 |
|---|---|
| **星云（默认）** | 极光背景 + 封面星球 + 64 段频谱环 + 粒子 |
| **黑胶** | 封面变成带沟槽高光的旋转黑胶盘，配唱针弧线；极光降低亮度 |
| **极光** | 隐藏封面与星环，整屏流动封面配色极光，歌词居中放大 |

切换通过播放坞/正在播放页的玻璃分段控件完成，带 400ms 过渡。

### 4.7 动效与可访问性

- 所有 hover / press / 切页使用缓动函数，避免线性跳变。
- 提供「降低动态效果」开关：关闭粒子、减少背景流动速度、把玻璃降级为不模糊的半透明面板。
- 文字与背景对比度以 WCAG AA 为目标；不用纯靠颜色表达状态，图标 + 文本同时提示。
- 不强制 60fps 之外的动画；窗口失焦时降低背景动画更新频率。

---

## 5. 信息架构与界面

### 5.1 主界面布局

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ ● BOB  网易云音乐                 [ 🔍 搜索歌曲、歌手、专辑      ⌘K ]       │
│ ┌────────────┐  ┌──────────────────────────────┐  ┌──────────────────────┐ │
│ │ 发现        │  │                              │  │ 正在播放              │ │
│ │ 搜索        │  │        BOB 声波星球          │  │ 歌名                  │ │
│ │ 正在播放     │  │   专辑封面 · 频谱环 · 极光     │  │ 歌手 · 专辑           │ │
│ │ 音乐库      │  │                              │  │ ──────────────────── │ │
│ │             │  │                              │  │ 歌词逐行高亮（滚动）   │ │
│ │ ♥ 我喜欢 12 │  └──────────────────────────────┘  │                      │ │
│ │ 登录 / 头像 │  ┌──────────────────────────────────────────────────────┐ │
│ └────────────┘  │ 发现 · 推荐歌单 / 新歌速递 / 热词                     │ │
│                   └──────────────────────────────────────────────────────┘ │
│ ┌──────────────────────────────────────────────────────────────────────────┐ │
│ │ [封面] 歌名 / 歌手  ♥   ⏮  ▶  ⏭   ━━━━━●──── 01:23 / 03:45  🔀 🔁 🔊 ≡ │ │
│ └──────────────────────────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────────────────────┘
```

### 5.2 页面与交互

| 页面 / 组件 | 内容与交互 |
|---|---|
| **发现** | 左侧舞台常驻；右侧玻璃面板：推荐歌单卡片（封面、名称、播放量）、新歌速递列表（封面、歌名、歌手、时长、播放、红心、加入队列）、热门搜索词胶囊 |
| **搜索** | 顶部大搜索框；Tab：单曲 / 歌单；结果计数；单曲列表支持“播放全部”、单击播放、加入队列、红心；歌单卡片可进入歌单详情；保留最近搜索（本地最多 8 条） |
| **正在播放** | 大星球 + 同步歌词；当前句高亮放大，点击任意歌词行跳转到对应时间；显示「极高 320kbps / 标准 / 试听」标签 |
| **音乐库** | 区块一：我喜欢的音乐（本地，带数量）；区块二：最近播放；区块三：登录后的网易云歌单；支持“播放全部” |
| **歌单详情** | 返回按钮、封面、标题、创建者、曲目数、描述（截断显示）；播放全部；曲目列表（序号、封面、歌名、歌手、专辑、时长、红心、加队列） |
| **底部播放坞** | 封面缩略图、歌名/歌手（点击进入正在播放）、红心、随机、上一首、玻璃球播放/暂停、下一首、循环模式、进度条（可拖动）、当前/总时长、音量（可静音）、队列按钮（带数量）、舞台模式切换 |
| **播放队列** | 右侧玻璃抽屉：当前播放 + 待播列表；点击跳转、单条移除、清空待播；显示总数 |
| **扫码登录** | 二维码（`https://music.163.com/login?codekey=<unikey>`）、状态文案（等待扫码 / 已扫码，请在手机确认 / 登录成功 / 二维码已过期，点击刷新）、过期自动刷新按钮；成功后展示头像昵称并可退出登录 |
| **Toast** | 底部居中（播放坞上方）短提示：版权受限、网络错误、已加入队列、登录成功等 |

### 5.3 加载 / 空 / 错误状态

- **加载**：玻璃骨架屏 + 微光扫过（shimmer）。
- **空态**：图标 + 说明 + 行动按钮（例如“去发现页逛逛”）。
- **错误**：保留页面框架，内容区显示错误卡片 + 「重试」；网络错误不清空已有队列。
- **版权受限 / 无播放地址**：Toast「版权受限，已为你跳到下一首」；若队列只有一首则停止并显示在播放坞。
- 连续多首失败时停止自动跳过并提示，避免无限循环。

### 5.4 键盘快捷键

| 快捷键 | 行为 |
|---|---|
| `Space` | 播放 / 暂停（焦点不在搜索框时） |
| `←` / `→` | 快退 / 快进 5 秒 |
| `Q` | 打开 / 关闭播放队列抽屉 |
| `Ctrl+K` / `Cmd+K` | 聚焦搜索框 |
| `M` | 静音 / 取消静音 |
| `Esc` | 清空搜索焦点 → 关闭队列抽屉 → 返回发现页 |

---

## 6. 技术架构

### 6.1 技术栈

| 模块 | 选型 | 版本基线 | 备注 |
|---|---|---|---|
| 渲染 / UI / 输入 | `bevy` | 0.20.1 | WESL `UiMaterial`、`Material2d`、`bevy_ui`、Wayland |
| 异步运行时 | `tokio` | 1 | 仅网络与后台任务；ECS 系统不直接做网络 IO |
| HTTP 客户端 | `reqwest` | 0.13.6 | 默认 rustls；启用 `json`、`query`、`stream` |
| JSON | `serde` / `serde_json` | 1 | API 模型与持久化 |
| 音频播放 | `rodio` | 0.23.0 | 启用 mp3、flac、wav 解码；独立音频线程 |
| 频谱分析 | `rustfft` | 6.4.1 | 2048 点 FFT → 32 个频段 → 64 段显示 |
| 封面解码 | `image` | 0.25.x | 与 Bevy 使用的版本对齐，避免重复编译版本 |
| 二维码 | `qrcode` | 0.15.0 | 生成二维码矩阵转为 Bevy 纹理 |
| 错误 | `thiserror` | 2 | 数据源与音频错误类型 |
| 日志 | `tracing` / `tracing-subscriber` | — | 开发诊断 |
| 测试 | `wiremock`、`tokio::test` | wiremock 0.6.5 | 数据源接口解析与状态逻辑测试 |

> 具体小版本在实现时通过 `Cargo.lock` 锁定；文档中的版本为 2027-01-02 查询到的当前版本。

### 6.2 目录结构（M1 实际）

```text
.
├── Cargo.toml
├── Cargo.lock
├── README.md
├── docs/DESIGN.md                 # 本文件
├── assets/
│   ├── fonts/                     # NotoSansCJKsc-Regular.otf、-Medium.otf、-Bold.otf、OFL.txt
│   ├── icons/                     # 28 个统一风格图标（compass/search/disc/library/play/pause/...）
│   ├── shaders/
│   │   ├── abyss.wesl             # L0 极光 / 星云背景
│   │   ├── orb.wesl               # L1 封面星球：SDF + 折射 + 色散 + 高光
│   │   ├── spectrum_ring.wesl     # L2 声波星环
│   │   ├── glass.wesl             # 玻璃：模糊背景采样 + 折射 + 边缘光
│   │   └── cover_thumb.wesl       # 圆角封面缩略图
│   └── textures/cover_demo.png    # 默认示例封面
├── src/
│   ├── main.rs                    # Bevy App 组装、窗口配置、SystemSet 顺序
│   ├── cli.rs                     # 命令行参数（截图 / 自动化 / 冒烟）
│   ├── sets.rs                    # BobSet：Input → SourceEvents → AudioEvents → Cover → UiSync → Visual
│   ├── format.rs                  # 时长 / 播放量 / 截断
│   ├── lyric.rs                   # LRC / 翻译解析与当前行定位
│   ├── persist.rs                 # state.json / session.json、自动保存、退出写入
│   ├── qr.rs                      # 扫码登录二维码纹理生成
│   ├── screenshot.rs              # Bevy 内置截图导出、BOB_STATUS、退出
│   ├── source/
│   │   ├── mod.rs                 # SourceService、SourceCommand / SourceEvent、后台 worker
│   │   ├── netease.rs             # 官方 REST 客户端（reqwest）、EAPI/旧通道登录与解析
│   │   ├── eapi.rs                # EAPI 请求加密（AES-128-ECB + MD5），带 OpenSSL 参考向量单测
│   │   ├── models.rs              # Song、Artist、Playlist、Account、HomeData、SearchResult、PlayableUrl、Lyric
│   │   ├── error.rs               # SourceError 分类与中文提示
│   │   └── cache.rs               # 音频 / 封面缓存与媒体域名校验
│   ├── audio/
│   │   ├── mod.rs                 # AudioService、rodio 播放线程、TapSource
│   │   └── spectrum.rs            # FFT、32 频段、平滑、能量、节拍
│   ├── visual/
│   │   ├── mod.rs                 # VisualPlugin、逐帧动画（真实频谱 + 调色板）
│   │   ├── backdrop.rs            # 两级离屏模糊（1/5、1/10）与窗口缩放同步
│   │   ├── cover.rs               # 封面解码、缓存、调色板应用
│   │   ├── glass.rs               # GlassMaterial / CoverThumbMaterial / 预设
│   │   ├── palette.rs             # 默认调色板、封面取色、过渡
│   │   └── stage.rs               # 极光 / 星球 / 星环材质与实体
│   ├── ui/
│   │   ├── mod.rs                 # UI 插件、组件标记、通用工具、HoverFeedbackExt
│   │   ├── icons.rs               # Icon 枚举、IconLibrary、icon() 辅助函数
│   │   ├── theme.rs               # 颜色 Token
│   │   ├── shell.rs               # 侧边栏、搜索框、正在播放面板、播放坞、Toast
│   │   ├── dynamic.rs             # 发现卡片、搜索面板、歌单详情重建
│   │   └── sync.rs                # 事件消费、输入、快捷键、播放坞/歌词/导航同步
│   └── state/
│       └── mod.rs                 # AppState、队列与自动跳过逻辑、动作函数
├── tests/fixtures/                # 真实接口响应样本（JSON，用于解析与 wiremock 单测）
└── artifacts/screenshots/         # m0.png、m1-*.png
```

### 6.3 核心数据流

```text
用户操作（Bevy UI 点击 / 键盘 / TextInput）
        │
        ▼
动作函数（src/state/mod.rs：trigger_search / play_list / toggle_play / seek_to …）
        │
        ├──► SourceCommand → SourceService（Tokio worker + reqwest）
        │           │
        │           ▼
        │    music.163.com REST API
        │           │
        │           ▼
        │    SourceEvent（HomeLoaded / SearchLoaded / PlaylistLoaded / AudioPrepared /
        │                  CoverLoaded / LyricLoaded / SongsLoaded）
        │           │
        ├──► AudioCommand → rodio 音频线程 → AudioEvent / AudioSnapshot
        │
        ▼
     ECS Resources（AppState / BackdropTargets / CoverInbox / PaletteState / AudioService）
        │
        ├──► UI 系统（ui::sync / ui::dynamic）更新 Bevy UI
        └──► 视觉系统（visual::animate_visuals）更新调色板、真实频谱、玻璃扫光
```

- **界面只发命令，不等待网络。** 所有请求由后台 worker 执行，结果以事件方式送回主线程。
- **请求去重：** 搜索与歌曲准备都用 `request_id` 校验，快速连续操作时旧结果会被丢弃，不会覆盖当前歌曲。
- **错误不崩溃：** 任何接口失败都转换为 `SourceError`，在对应区域展示错误与重试按钮；播放失败通过 Toast 提示并自动跳过。

### 6.4 线程模型

| 线程 | 职责 |
|---|---|
| Bevy 主线程 | 渲染、UI、输入、动画、状态机；不做阻塞 IO |
| Tokio worker | 调用网易云 REST、下载封面/音频缓存、二维码轮询 |
| 音频线程 | rodio 输出设备、解码、播放控制；持有一个采样包装 Source |
| 频谱分析线程 | 从环形缓冲区取 PCM → Hann 窗 → 2048 点 FFT → 32 频段 → 发布 `Spectrum` |

### 6.5 渲染管线

```text
完整目标（M1/M2 逐步补齐）：
内容相机（HDR）
  ├─ L0 全屏极光背景 (abyss.wesl)
  ├─ L1 封面星球 (orb.wesl)
  ├─ L2 频谱星环 (spectrum_ring.wesl)
  └─ L3 光尘粒子 (particles.wesl)
        │
        ▼
  后处理（Bloom、Tonemapping）
        │
        ▼
  预 UI 模糊链（两级离屏：1/5 与 1/10）
        │
        ├─ light 纹理（1/5 分辨率）
        └─ heavy 纹理（1/10 分辨率）
        │
        ▼
  UI 相机 + Bevy UI
    └─ GlassMaterial 采样 light/heavy 纹理
        │
        ▼
  窗口输出
```

**M2 已实现的实际管线：**

```text
离屏 light 相机（order -2）：同一舞台 → 1/5 分辨率纹理
离屏 heavy 相机（order -1）：同一舞台 → 1/10 分辨率纹理
主窗口相机（order 0，IsDefaultUiCamera）
  ├─ 渲染舞台：极光背景 + 封面星球 + 声波星环 → 窗口
  └─ 渲染 Bevy UI
       └─ GlassMaterial：采样 light/heavy 纹理（5-tap 平滑）
            + SDF 圆角 + 边缘折射 + 边缘色散 + 边缘高光 + 扫光
```

**M1 实际行为：**

- 真实音频经 `TapSource` → 2048 点 FFT → 32 个对数频段，折叠为 16 个显示频段后驱动 `spectrum_ring.wesl`；同时驱动 `orb.wesl` 的脉冲与 `abyss.wesl` 的流动速度 / 亮度。
- 封面加载后替换 `OrbMaterial.cover` 与播放坞缩略图，并从封面提取 5 色调色板平滑应用。
- 打开搜索 / 歌单 / 正在播放 / 音乐库浮层时，星球与星环通过 `Visibility::Hidden` 隐藏，避免背景细节干扰文字；返回发现页后恢复。
- 内容浮层（搜索 / 歌单 / 正在播放 / 音乐库 / 队列抽屉）使用更高不透明度的玻璃预设（tint alpha 0.92），保证列表可读性，同时保留边缘折射与极光透出。
- 舞台模式：
  - **星云**：`orb.wesl` 绘制圆角方块封面星球；星环显示。
  - **黑胶**：`orb.wesl` 绘制圆形唱片（旋转封面采样、沟槽明暗、中心标签、主轴孔、旋转高光）。
  - **极光**：隐藏星球与星环，`abyss.wesl` 通过 `aurora = 1` 增强流动极光带。
- L3 光尘粒子在 `abyss.wesl` 中程序化生成（柔和漂移光点），随能量与极光模式增强，无需额外渲染通道。
- Bloom 后处理尚未启用；发光感由着色器自身的渐变与叠加实现。
- 所有全屏着色器使用统一从 Bevy 全局时间读取的 `time`，动画不依赖 CPU 逐帧改材质。
- 开启「降低动态效果」时，动画时间放慢到 20%，真实频谱不再驱动舞台（使用静态低值），背景与玻璃扫光继续以慢速运行。
- 当窗口缩放或 DPI 改变时重建离屏纹理并更新相机投影。
- 颜色空间：内容相机与离屏目标均为 `Bgra8UnormSrgb` 非 HDR。

### 6.6 着色器职责

| 文件 | 输入 | 输出 / 效果 |
|---|---|---|
| `abyss.wesl` | 时间、能量、5 色调色板 | 域扭曲 FBM 极光、星云、暗角、颗粒 |
| `orb.wesl` | 封面纹理、hover/视差、切换进度 | SDF 圆角遮罩；边缘折射采样 + RGB 色散；Fresnel 边光；镜面扫光；切歌涟漪 |
| `spectrum_ring.wesl` | 64 段幅值、调色板、时间 | 环形频谱条/流光环，支持能量增强与拖尾 |
| `particles.wesl` | 时间、能量、随机种子 | 256 个低密度光尘，径向漂移与闪烁 |
| `glass.wesl` | 统一 uniform + light/heavy 模糊纹理 | 见 4.5 节 |

### 6.7 音频与频谱管线

1. 播放歌曲时，`NeteaseSource` 解析出 `url`、`br`、`size`、`trial` 等信息。
2. 若 `~/.cache/bob/audio/<id>.mp3` 已存在且大小有效，直接播放；否则下载到临时文件，成功后原子重命名，再播放。
3. 音频线程用 rodio 解码、输出。
4. 解码后的 PCM 经过自定义 `TapSource`：
   - 写入固定容量环形缓冲区（覆盖最旧样本，不阻塞音频回调）。
   - 记录当前播放位置对应的采样计数，用于与 UI 进度对齐。
5. 分析线程每约 16ms 读取最新 2048 个单声道样本：
   - 乘 Hann 窗
   - `rustfft` 做 2048 点 FFT
   - 幅度转 dB，映射并合并成 32 个对数频段（低频更细）
   - 每频段做 attack/release 平滑
   - 计算总能量、低频能量与节拍脉冲（低频能量超过移动均值 + 阈值时触发，带衰减）
6. 发布到 `Spectrum` 资源：`bands: [f32; 32]`、`energy: f32`、`beat: f32`。
   - 星环显示 64 段（32 段镜像或插值）。
   - 极光亮度/流速、星球脉冲、粒子速度读取 `energy` 与 `beat`。
7. 暂停时停止更新频谱并逐渐衰减到 0；切歌时清空环形缓冲区。

**播放控制：** 播放 / 暂停、上一首、下一首、拖动进度、音量、静音、单曲循环 / 列表循环 / 随机播放。

**循环与随机规则：**

- 列表循环：到末尾回到第一首；单曲循环：重播当前；随机播放：维护已洗牌顺序，上一首回到历史栈。
- 播放失败（版权受限、下载失败、音频解码失败）：Toast 提示并自动跳到下一首；连续失败达到队列长度时停止。

### 6.8 封面与取色

- 封面 URL 来自歌曲详情或歌单详情，统一把 `http://` 转为 `https://`。
- 封面缓存路径：`~/.cache/bob/covers/<sha256(url)>.jpg`。
- 封面加载成功后：
  - 作为 `Image` 资源交给 `orb.wesl` 与播放坞缩略图。
  - 降采样到 40×40，过滤低饱和/过暗/过亮像素，聚类选取 5 个代表色，生成调色板。
  - 调色板通过弹簧插值平滑过渡到新颜色。
- 封面缺失时使用 BOB 默认品牌渐变。

### 6.9 持久化

| 文件 | 内容 |
|---|---|
| `~/.config/bob/state.json` | 版本号、音量、静音、循环模式、舞台模式（星云/黑胶/极光）、降低动态效果开关、红心歌曲（完整 `Song`）、最近播放（最多 50 首）、播放队列、当前曲目索引 |
| `~/.config/bob/session.json` | 网易云登录 Cookie 字符串、账号资料（用户 ID、昵称、头像 URL、VIP 类型） |

- 权限：`session.json` 在 Linux 上设为 `0600`。
- 环境变量覆盖：`BOB_CONFIG_DIR`、`BOB_CACHE_DIR`（便于测试）。
- 写入方式：临时文件 + 原子重命名。状态变化后防抖 0.8 秒写入；`Last` 调度中监听 `AppExit`，退出前再立即写入一次。
- 启动恢复：读取 `state.json` 恢复红心、最近播放、队列、音量、舞台模式等；恢复队列当前歌曲的封面与歌词，但**不自动播放**。若存在 `session.json`，启动时调用 `/api/w/nuser/account/get` 校验登录态；无效则清除会话并提示重新登录。
- 损坏的 `state.json` 会被备份为 `state.json.bak` 并使用默认值。
- 不保存密码；Cookie 仅用于请求网易云接口。

### 6.10 错误模型

`SourceError` 分类：

| 类型 | 场景 | 用户提示 |
|---|---|---|
| `Network` | 连接失败、超时 | 网络连接失败，请检查网络后重试 |
| `Upstream` | HTTP 非 2xx、网易云返回非 200 code | 网易云音乐服务暂时不可用，请稍后重试 |
| `Auth` | 登录失效、未登录访问账号接口 | 登录已失效，请重新扫码登录 |
| `Unavailable` | 歌曲无播放地址、版权受限 | 版权受限，暂时无法播放 |
| `Parse` | 响应结构异常 | 数据解析失败，请稍后重试 |
| `RiskControl` | 登录接口返回 -462 / -460 / 8810 / 8821，或 403 / 429 / 503 | 登录触发安全风控，请稍后重试或手动导入 Cookie |
| `Audio` | 无音频设备、解码失败 | 无法播放音频：<details> |

---

## 7. 网易云音乐数据源

### 7.1 原则

- **直接调用 `https://music.163.com/api/...` 官方接口，纯 Rust `reqwest` 实现。**
- 不引入 Node.js、npm、任何 Node 运行时或需要 Node 的中间服务。
- 请求头：
  - `User-Agent`: 桌面 Chrome UA
  - `Referer`: `https://music.163.com/`
  - `Cookie`: 登录后由二维码登录流程得到的 Cookie（未登录时为空）

### 7.2 接口清单（2027-01-02 实测）

| 用途 | 方法与路径 | 关键参数 | 备注 |
|---|---|---|---|
| 搜索歌曲 | `GET /api/search/get/web` | `s`, `type=1`, `limit`, `offset` | 结果不含专辑封面，需用歌曲详情补全 |
| 搜索歌单 | `GET /api/search/get/web` | `s`, `type=1000`, `limit`, `offset` | 封面、创建者、播放量 |
| 歌曲详情 | `GET /api/song/detail` | `ids=[id1,id2,...]` | 补全封面、专辑、时长、歌手 |
| 播放地址 | `GET /api/song/enhance/player/url/v1` | `ids=[id]`, `level=exhigh`, `encodeType=mp3` | 返回 `url`、`br`、`size`、`freeTrialInfo`、`code` |
| 歌词 | `GET /api/song/lyric` | `id`, `lv=1`, `tv=-1`, `kv=1` | `lrc.lyric` 原文，`tlyric.lyric` 翻译 |
| 新歌推荐 | `GET /api/personalized/newsong` | `limit` | 取 `result[].song.id` 后用歌曲详情补全 |
| 推荐歌单 | `GET /api/personalized/playlist` | `limit` | 封面、名称、播放量、曲目数 |
| 排行榜列表 | `GET /api/toplist` | — | 备用 / 发现页补充 |
| 歌单详情 | `GET /api/playlist/detail` | `id` | `result.playlist` 含 `tracks`、`coverImgUrl`、`creator`、`description` |
| 二维码 key | **EAPI** `POST https://interfacepc.music.163.com/eapi/login/qrcode/unikey`；回退 `POST /api/login/qrcode/unikey` | EAPI 密文（内含 `type=3`）；旧通道表单 `type=3` | 返回 `unikey` |
| 二维码状态 | **EAPI** `POST https://interfacepc.music.163.com/eapi/login/qrcode/client/login`；回退 `POST /api/login/qrcode/client/login` | EAPI 密文（含 `key`、`type=3`）；旧通道表单 `key`、`type=3` | 800 过期 / 801 等待 / 802 已扫码 / 803 成功；风控 `-462` / `-460` / `8810` / `8821` 等；成功时 `Set-Cookie` 登录凭据 |
| 账号信息 | `GET /api/w/nuser/account/get` | Cookie 头（登录后附加 `os=pc; appver=8.10.35`） | `account`、`profile` |
| 用户歌单 | `GET /api/user/playlist` | `uid`, `limit=30`, `offset=0` + Cookie | 含“我喜欢的音乐” |
| 红心同步（可选） | `POST /api/radio/like` | 需 weapi 加密 | 可选增强，本次未实现；红心仅本地保存 |

**实测记录：**

- 搜索「起风了」→ `200`
- 歌曲详情 `1330348068` → `200`
- 播放地址 `1330348068`（`level=exhigh`）→ `200`，返回 320kbps MP3
- 歌词 `1330348068` → `200`
- 新歌推荐、推荐歌单、排行榜、歌单详情均 `200`
- 搜索歌单 `关键词=华语` → `200`
- 无直链歌曲（如 `28815250`）→ `url: null`，按版权受限处理

> 接口为第三方非官方公开接口，可能变动。变动时只需调整 `source/netease.rs` 的解析层。
>
> **接入状态**：M1 已接入 `search_songs`（type=1）、`song_details`、`home`（newsong + playlist）、`playlist_detail`、`lyric`、`playable_url`（v1 + 回退）；M2 已接入歌单搜索（type=1000）UI；M3 已接入二维码登录（`/api/login/qrcode/unikey`、`/api/login/qrcode/client/login`）、账号信息（`/api/w/nuser/account/get`）、用户歌单（`/api/user/playlist`）。红心写回（`/api/radio/like` + weapi）为可选增强，本次未实现。

### 7.3 数据模型

```rust
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Artist {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Song {
    pub id: u64,
    pub name: String,
    pub artists: Vec<Artist>,
    pub album: String,
    pub cover_url: String,
    pub duration_ms: u64,
    pub fee: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Playlist {
    pub id: u64,
    pub name: String,
    pub cover_url: String,
    pub creator: String,
    pub description: String,
    pub play_count: u64,
    pub track_count: u64,
    pub tracks: Vec<Song>, // 列表场景为空；详情场景填充
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PlayableUrl {
    pub song_id: u64,
    pub url: String,
    pub bitrate: u32,
    pub size: u64,
    pub trial: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Lyric {
    pub lrc: String,
    pub translation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub user_id: u64,
    pub nickname: String,
    pub avatar_url: String,
    pub vip_type: u32,
}
```

### 7.4 播放地址与版权策略

- 调用 `/api/song/enhance/player/url/v1`，`level=exhigh`，`encodeType=mp3`。
- `url` 为空或 `code` 非 200 → `SourceError::Unavailable`，UI 提示「版权受限，暂时无法播放」并自动跳下一首。
- `freeTrialInfo` 非空 → 标记为试听片段（`trial = true`），仍可播放，UI 显示「试听」标签。
- 返回的 URL 有时效性（`expi` 约 1200 秒），下载失败时重新解析一次。
- 不尝试从第三方灰色音源替换 URL。

### 7.5 扫码登录流程（M3 + 风控修复）

1. 用户点击登录卡片 → 打开登录弹窗，发送 `SourceCommand::QrKey`。
2. **出码（EAPI 客户端通道优先）**：
   - `POST https://interfacepc.music.163.com/eapi/login/qrcode/unikey`，表单 `params=<EAPI 密文>`。
   - EAPI：AES-128-ECB（key `e82ckenh8dichen8`，PKCS#7 填充，大写十六进制），明文包含 `header`（os=pc、appver=3.1.17.204416、deviceId、osver、buildver、resolution、channel、requestId、__csrf 等）与 `e_r=false`。
   - 失败时回退旧通道：`POST https://music.163.com/api/login/qrcode/unikey`（表单 `type=3`）。
   - 返回 `unikey` 后生成二维码 URL：`https://music.163.com/login?codekey=<unikey>&chainId=v1_unknown-<random>_web_login_<ms>`。
3. **轮询**：每 2 秒调用 `POST /eapi/login/qrcode/client/login`（`key=<unikey>&type=3`，EAPI 客户端通道优先，失败回退 `POST /api/login/qrcode/client/login`）：
   - `800`：二维码过期 → 提示并允许刷新
   - `801`：等待扫码
   - `802`：已扫码，请在手机上确认
   - `803`：登录成功 → 合并响应的 `Set-Cookie` 与响应体 `cookie`，剔除 `Max-Age` / `Expires` / `Path` 等属性，得到 `name=value` 串并写回客户端
   - 风控码 `-462 / -461 / -460 / 450 / 460 / 8810 / 8821`：返回 `SourceErrorKind::RiskControl`，弹窗提示「登录触发安全风控，请稍后重试或手动导入 Cookie」，并保留手动导入入口
   - 两条通道都失败时：优先保留风控错误，否则优先保留非网络错误
4. 调用 `/api/w/nuser/account/get` 拉取账号资料并保存到 `session.json`。
5. 调用 `/api/user/playlist?uid=<uid>` 拉取歌单列表。
6. **手动导入 Cookie（风控兜底）**：用户可把浏览器中的 `MUSIC_U=...; __csrf=...`（或带 `Cookie:` 前缀、带 `Path` 等属性、甚至裸 `MUSIC_U` 值）粘贴到弹窗输入框，点击「使用 Cookie 登录」或按 Enter：
   - `normalize_cookie_input` 清理并规范化 Cookie；
   - 发送 `SourceCommand::ImportCookie`，worker 设置 Cookie 并调用账号接口校验；
   - 校验成功：写入 `session.json`、加载用户歌单、关闭弹窗并 Toast 欢迎；
   - 校验失败：清除无效 Cookie，Toast「Cookie 无效或已过期」，弹窗保留。
7. 退出登录：清除 `session.json` 与内存中的 Cookie，红心/最近播放等本地数据保留。

### 7.6 数据源抽象

```rust
pub trait MusicSource: Send + Sync {
    fn search_songs(&self, keyword: &str, limit: u32, offset: u32) -> Result<SearchResult<Song>, SourceError>;
    fn search_playlists(&self, keyword: &str, limit: u32, offset: u32) -> Result<SearchResult<Playlist>, SourceError>;
    fn home(&self) -> Result<HomeData, SourceError>;
    fn playlist_detail(&self, id: u64) -> Result<Playlist, SourceError>;
    fn lyric(&self, id: u64) -> Result<Lyric, SourceError>;
    fn playable_url(&self, id: u64) -> Result<PlayableUrl, SourceError>;
    fn qr_key(&self) -> Result<String, SourceError>;
    fn qr_check(&self, key: &str) -> Result<QrStatus, SourceError>;
    fn account(&self) -> Result<Option<Account>, SourceError>;
    fn user_playlists(&self, uid: u64) -> Result<Vec<Playlist>, SourceError>;
}
```

`NeteaseSource` 是唯一默认实现。测试中使用 mock 实现或本地 `wiremock` 服务。

---

## 8. 里程碑与验收

| 阶段 | 交付物 | 验收标准 |
|---|---|---|
| **M0 视觉垂直切片** ✅ 已完成（2027-01-02） | Bevy 窗口（1440×900 基准）；极光背景 + 封面星球 + 频谱环（测试或真实短音频信号）；一块真实背景模糊/折射的玻璃面板；中文标题与字体加载 | `cargo run` 在 Wayland 下启动；Bevy 内置截图导出 PNG，可见模糊、折射、中文；稳定运行，目标 60fps；`cargo fmt --check`、`cargo clippy`、`cargo test` 通过 |
| **M1 数据与播放** ✅ 已完成（2027-01-02） | `source/netease.rs` 官方 REST 客户端；发现页、搜索、歌单详情数据；`/song/url/v1` 解析 + 缓存；rodio 播放/暂停/进度/音量；真实 FFT 驱动星环与背景 | 搜索「起风了」能播放，页面进度、音频与频谱同步变化；暂停/继续/拖动/音量正常；版权受限歌曲自动跳过；接口解析有 fixture 单测 |
| **M2 完整界面与体验** ✅ 已完成（2027-01-02） | 发现 / 搜索（单曲+歌单）/ 歌单详情 / 正在播放+歌词 / 音乐库 / 队列抽屉 / 红心 / 最近播放 / 播放坞 / 加载-空-错误态 / 键盘快捷键 / 三种舞台模式 | 所有核心页面可访问、可操作；播放队列与循环规则通过单测；错误不崩溃；切换歌曲/页面过渡正常 |
| **M3 登录与打磨** ✅ 已完成（2027-01-02） | 扫码登录、账号资料、用户歌单；(可选) 网易云红心同步；持久化恢复；三模式舞台；降低动态效果开关；README 与最终截图 | 重启后红心/队列/音量/登录状态恢复；扫码登录后能看到账号歌单；`cargo build --release` 成功；最终验收清单全部通过 |

**M0 验收记录（2027-01-02）：**

- 在 KDE Wayland 下验证：`env -u DISPLAY WAYLAND_DISPLAY=wayland-1 cargo run -- --screenshot artifacts/screenshots/m0.png --warmup-frames 40` 成功，不依赖 X11/XWayland。
- 截图由 Bevy 内置 `Screenshot::primary_window()` + `ScreenshotCaptured` 导出，分辨率为 2592×1620（1440×900 逻辑像素 × 系统缩放 1.8）。
- 截图 `artifacts/screenshots/m0.png` 可见：极光背景、带折射/边缘高光的封面星球、64 段声波星环、玻璃侧边栏 / 正在播放面板 / 推荐卡片 / 播放坞，以及完整中文界面。
- 字体：`assets/fonts/NotoSansCJKsc-Regular.otf` 与 `NotoSansCJKsc-Bold.otf`（Noto Sans CJK SC，SIL OFL 1.1）。
- 自动化检查：`cargo fmt --check` 通过；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 15 个单元测试全部通过。
- M0 使用合成频谱（`demo_bands`）与静态展示数据；真实网易云数据、真实音频与 FFT 在 M1 接入（M1 起 `demo_bands` 已被真实频谱 + 空闲呼吸频谱取代）。

**M1 验收记录（2027-01-02）：**

- **官方 REST 直连（纯 Rust）**：`src/source/netease.rs` 使用 `reqwest 0.13.6` 请求 `https://music.163.com/api/...`，不依赖任何 Node.js 服务。
- **实时网络搜索 + 播放**：`env -u DISPLAY WAYLAND_DISPLAY=wayland-1 XDG_SESSION_TYPE=wayland cargo run -- --search 起风了 --play-first --exit-after 16`
  - 搜索「起风了」成功：30 首（共 329 首）
  - 音频准备成功：`song_id=1330348068 bitrate=320000 trial=false`
  - `BOB_STATUS`：`playback=Playing`，进度持续推进，`spectrum_energy≈0.28`，16 个显示频段非零
  - 退出码 `0`
- **版权受限自动跳过**：`cargo run -- --play-ids 28815250,1330348068 --exit-after 12`
  - 日志：`准备音频失败: song_id=28815250 [unavailable] 版权受限，暂时无法播放`
  - 自动跳到 `song_id=1330348068`（《起风了》）
  - `BOB_STATUS`：`song_id=1330348068 playback=Playing position_ms=11425 spectrum_energy=0.3709`，退出码 `0`
- **真实音频控制**：`cargo test live_audio_and_spectrum_smoke -- --ignored --nocapture`
  - 播放中：`position_ms=2465`，`energy=0.2893`
  - 暂停：`pos=2470 later=2470`
  - 继续：`position_ms=3145`
  - 跳转到 60 秒：`position_ms=60465`
  - 退出码 `0`
- **真实网络解析冒烟**：`cargo test live_netease_smoke -- --ignored` → 通过（发现页、搜索、播放地址、歌词、歌单详情）。
- **Wayland 原生验证**：`DISPLAY` 未设置、`WAYLAND_DISPLAY=wayland-1` 下导出以下截图（均为 2592×1620，Bevy 内置截图）：
  - `artifacts/screenshots/m1-discover.png`（发现页真实数据）
  - `artifacts/screenshots/m1-discover-playing.png`（封面星球 + 真实封面 + 真实歌词 + 频谱）
  - `artifacts/screenshots/m1-search-playing.png`（搜索「起风了」并播放）
  - `artifacts/screenshots/m1-playlist.png`（热歌榜详情）
- **自动化检查**：`cargo fmt --check` 通过；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 共 83 个测试：81 passed、2 ignored（ignored 的两个为需要真实网络/声卡的测试，已用 `--ignored` 单独跑通）。
- **M1 未包含（属于 M2/M3）**：歌单搜索 Tab、队列抽屉、音乐库页、黑胶/极光模式、扫码登录、持久化、Bloom 与独立粒子层。

**M2 验收记录（2027-01-02）：**

- **交付功能**：
  - 搜索双 Tab（单曲 / 歌单），歌单搜索走 `/api/search/get/web?type=1000`，可进入歌单详情。
  - 正在播放全屏页：大标题 / 歌手 / 专辑 / 音质、7 行歌词窗口（当前句固定居中）、进度条、播放控制、红心、循环模式、三种舞台模式。
  - 音乐库：我喜欢的音乐（完整 `Song` 列表）、最近播放（实际开始播放时记录，去重，最多 50 首）、空态。
  - 播放队列抽屉：当前 + 后续最多 7 行、点击跳转、单曲移除、清空待播、空态；移除当前歌曲自动续播下一首。
  - 舞台模式：星云（默认）、黑胶（圆形旋转唱片）、极光（隐藏星球/星环 + 增强极光带）；右侧面板与全屏正在播放页均可切换。
  - 程序化光尘粒子（`abyss.wesl`）。
  - 快捷键：`Q` 队列、`Esc` 逐级返回、`Space`、`←/→`、`M`、`Ctrl/Cmd+K`。
  - 所有浮层具备加载 / 空 / 错误 / 重试状态（见各 builder）。
- **自动化检查**：`cargo fmt --check` 通过；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 共 98 个测试：96 passed、2 ignored；`cargo test -- --ignored` 2 passed。
- **Wayland 原生端到端运行**（均为 `DISPLAY` 未设置、仅 `WAYLAND_DISPLAY=wayland-1`，退出码 0）：
  - 发现页：`m2-discover.png`（空闲）、`m2-discover-playing.png`（播放中，`position_ms=5410`，`spectrum_energy=0.1207`）。
  - 搜索并播放：`--search 起风了 --play-first` → 搜索 30 首（共 329 首），`song_id=1330348068`，`bitrate=320000`，`position_ms=4300`，`spectrum_energy=0.3160`，截图 `m2-search-playing.png`。
  - 搜索歌单：`--search 华语 --play-first --after-play search-playlists` → 歌单搜索成功，截图 `m2-playlists.png`。
  - 歌单详情：`--playlist 3778678` → 「热歌榜」200 首，截图 `m2-playlist.png`。
  - 正在播放页：`--after-play nowplaying` → `view=NowPlaying`，`position_ms=4175`，`spectrum_energy=0.3075`，截图 `m2-nowplaying.png`。
  - 队列抽屉：`--after-play queue` → `queue_len=30`，截图 `m2-queue.png`。
  - 音乐库：`--after-play library-liked` → `view=Library`，`liked=1`，截图 `m2-library.png`。
  - 黑胶 / 极光：`--after-play vinyl` / `--after-play aurora` → 截图 `m2-vinyl.png`、`m2-aurora.png`。
- **已知未完成（M3 / 后续）**：扫码登录与用户歌单、本地持久化、网易云红心同步、降低动态效果开关、Bloom 后处理、Windows/macOS 验证。
- **M2 实现上的取舍**：
  - 队列抽屉和内容浮层采用“重建子节点”而非细粒度 diff；重建由 `AppState::revision` 触发，播放进度不触发重建。
  - 歌词当前展示原文，翻译已在 `Lyric` 中解析但 UI 暂未显示；点击歌词跳转尚未实现。
  - 搜索 / 歌单列表固定显示前 8 / 10 首，未做虚拟滚动（全部条目仍会进入播放队列）。

**M3 验收记录（2027-01-02）：**

- **交付功能**：
  - **扫码登录**：EAPI 客户端通道（`interfacepc.music.163.com/eapi/login/qrcode/*`，`type=3`）优先、旧 API 表单回退；本地生成带 `chainId` 的二维码纹理（`src/qr.rs`）；每 2 秒轮询；支持 800 过期、801 等待、802 已扫码、803 成功；风控提示与手动导入 Cookie 兜底。
  - **Cookie 合并**：803 时合并响应头 `Set-Cookie` 与响应体 `cookie` 字段，剔除 `Max-Age`、`Expires`、`Path` 等属性；写回客户端用于后续请求。
  - **账号资料**：`/api/w/nuser/account/get` 解析昵称、用户 ID、头像（统一为 https）、VIP 类型。
  - **网易云歌单**：`/api/user/playlist` 拉取当前账号歌单，显示在「音乐库 → 网易云歌单」，可点击进入详情播放；支持刷新。
  - **登录弹窗**：未登录显示二维码、状态文案、过期刷新、错误重试；已登录显示账号信息与「退出登录」。
  - **持久化**：`src/persist.rs` 读写 `state.json` 与 `session.json`；启动恢复红心、最近播放、队列、当前歌曲、音量、静音、循环模式、舞台模式、降低动态效果；不自动播放，仅恢复封面与歌词；退出时立即写入。
  - **登录态校验**：启动时若存在 Cookie 则请求账号接口；无效 / 过期时自动清除 `session.json` 并提示重新登录。
  - **可访问性**：侧边栏「降低动态效果」开关。
- **自动化检查**：`cargo fmt --check` 通过；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 共 139 个测试：137 passed、2 ignored；`cargo test -- --ignored` 2 passed（含真实 EAPI `qr_key` 获取与 801 轮询）。
- **扫码登录风控修复（追加验证）**：
  - EAPI 客户端通道在真实 `interfacepc.music.163.com` 上验证成功（`qr_key_eapi` + `qr_check_eapi` 均通过，live_netease_smoke）。
  - 旧 API 返回 `-462` / `8821` 等风控码时映射为 `SourceErrorKind::RiskControl`，界面提示「登录触发安全风控，请稍后重试或手动导入 Cookie」；403 / 429 / 503 同样按风控提示。
  - 手动导入 Cookie 在本地 mock 服务上验证：`--import-cookie 'MUSIC_U=mock; __csrf=mockcsrf' --exit-after 6` → 日志「Cookie 登录成功：小波 (UID 10001)」「已加载 3 个网易云歌单」，`session.json` 权限 0600。
  - 单元测试覆盖 EAPI AES-128-ECB + PKCS#7（OpenSSL 参考向量 `6B5B9DBC...46AD12B`）、`chainId` 生成、Cookie 合并、风控错误合并优先级、Cookie 输入规范化、`ImportCookie` worker 校验。
  - 真实手机扫码确认（803）仍需用户在网易云 App 中完成；若手机端提示风控/云服务不可用，使用弹窗中的手动导入 Cookie 兜底。
- **最大化 / 窗口缩放布局修复**：
  - 问题：M2 之前所有顶层玻璃面板使用 1440×900 固定坐标，最大化后内容停留在左上角。
  - 方案：`ui::LayoutSlot` 标记 + `ui::sync::sync_layout` 每帧检测逻辑窗口尺寸变化并按固定边距 / 弹性宽度重算布局；发现页卡片与错误卡片改为 `flex_grow: 1`；舞台中心改为与世界坐标无关的常量 `(-56, 77)`（顶部 40px 标题栏 + 内容起始 y=52，推导见 `visual/stage.rs` 注释）。
  - **自定义玻璃标题栏**：`Window.decorations = false` 去掉桌面环境默认标题栏；`ui::shell::spawn_title_bar` 绘制 40px 高、使用 `glass.titlebar` 材质的客户端标题栏，包含品牌标志、标题、可拖拽区域（`Window::start_drag_move`，双击 `set_maximized` 切换）以及自绘的最小化 / 最大化 / 关闭按钮；四周另有 5–12px 透明缩放热区（`Window::start_drag_resize`）。布局整体下移，内容从 y=52 开始。
  - 验证：在本机 3072×1920 @ 1.8 缩放的 1706×1067 逻辑屏幕上，以 `--window-size 1706x1066` 运行，实际窗口为 1706×993 逻辑像素（3071×1787 物理像素），全部面板铺满窗口且无重叠，见 `artifacts/screenshots/m3-maximized.png`、`m3-maximized-search.png`；1440×900 默认布局见 `m3-default.png`。
  - 新增 `--window-size <WxH>` 参数（默认 `1440x900`），用于调试与自动化验证。
  - 最终 release 构建验证（从 `/tmp` 运行）：`target/release/bob --window-size 1706x1066 --play-first --screenshot /tmp/bob-release-max.png ...` → 截图 3071×1787，`BOB_STATUS` 显示 `playback=Playing position_ms=5580 spectrum_energy=0.1963`，退出码 `0`。
- **端到端验证（2027-01-02）**：
  - **持久化恢复**：以 `BOB_CONFIG_DIR=/tmp/bob-cfg-persist` 运行 `--search 起风了 --play-first --after-play library-liked --exit-after 6`，生成 `state.json`（liked=1、recent=1、queue=30、current_index=0）；重启同一配置目录后 `BOB_STATUS` 显示 `song_id=1330348068 song_name="起风了" playback=Idle position_ms=0 duration_ms=325868 liked=1 queue_len=30`，截图 `m3-restored.png`。
  - **二维码获取（真实接口）**：`--open-login` 在 `DISPLAY` 未设置、仅 Wayland 下成功获取真实 unikey 并显示二维码，状态为「请使用网易云音乐 App 扫码登录」，截图 `m3-login.png`；随后真实轮询返回 801。
  - **登录 803 → 账号 → 歌单 → 会话落盘（本地 mock 验证）**：使用仅用于测试的本地反向代理，`--open-login` 运行中第一次轮询 801、第二次返回 803 + `Set-Cookie`；日志依次出现「扫码登录成功，正在获取账号资料」「账号已加载：小波 (UID 10001)」「已加载 3 个网易云歌单」，`session.json` 权限 `0600`，内容包含 `MUSIC_U=mock; __csrf=mockcsrf` 与账号资料。
  - **登录态启动恢复（本地 mock 验证）**：重启并运行 `--search 起风了 --play-first --after-play library-cloud`，日志显示账号与 3 个歌单加载成功，`BOB_STATUS` 显示 `view=Library`、`playback=Playing`（其中账号「小波」与歌单为测试数据）。
  - **无效登录态清理（真实接口）**：写入无效 `MUSIC_U=invalid-cookie-value` 后启动，日志显示「登录态无效或已失效」，`session.json` 被清除。
  - **发布构建**：`cargo build --release` 成功。从 `/tmp` 目录运行 `target/release/bob --search 起风了 --play-first --exit-after 8`（纯 Wayland，`BOB_CONFIG_DIR=/tmp/bob-cfg-release-final`），内嵌资源加载正常、无资源缺失错误；`BOB_STATUS` 显示 `playback=Playing position_ms=7415 spectrum_energy=0.3090`，退出码 `0`。
- **未完成 / 明确取舍**：
  - 真实手机扫码确认（803）无法在无账号环境下验证；真实接口的 key 获取与 801 轮询已验证，803 及之后流程用本地 mock 验证。
  - 未实现网易云红心写回（需要 weapi 加密），红心仅本地保存（D14）。
  - 未启用 HDR / Bloom 后处理。
  - 歌词翻译未展示、点击歌词跳转未实现。
  - 未在 Windows / macOS 上构建或运行。

**视觉精致度提升（v1.3，2027-01-02）：**

- **问题诊断**（基于用户截图 + 代码审计）：
  - 图标缺失：全部用文字字符（`发/搜/播/库/喜/近/|◀/▶|/词/≡/×/♥`）。
  - 字体层级单薄：只有 Regular/Bold 两个字重，10–11px 小字对比度不足（`text_tertiary` 约 3.62:1、`text_hint` 约 2.43:1）。
  - 右侧正在播放面板内容稀疏，5 行歌词未填满，且把作词/作曲/编曲/制作人当歌词显示。
  - 播放坞控件视觉重量不一致，上一首/下一首/歌词/队列等是文字符号。
  - 发现页三张卡片语义不一致（新歌卡片显示歌名，歌单卡片显示曲目数/播放量），窄宽度下标题与“打开”重叠。
  - 多数可点击控件没有 hover 反馈。
- **修复**：
  - 新增 `assets/icons/` 28 个图标与 `src/ui/icons.rs`（`Icon`、`IconLibrary`、`icon()`），导航、播放坞、标题栏、列表行、按钮全部改用图标；播放/暂停、红心、循环模式通过 `DynamicIcon` 实时切换。
  - 新增 `NotoSansCJKsc-Medium.otf`；`UiFonts` 提供 `regular/medium/bold`；调整颜色 alpha：secondary 0.72、tertiary 0.58、hint 0.44。面板上实测：primary 10.26:1、secondary 6.59:1、tertiary 4.87:1、hint 3.49:1。
  - 右侧正在播放面板：增加 64×64 封面缩略图；歌词槽位 5 → 7，当前句固定居中（20px Bold + 青色竖条），邻近句 15px Medium，其它 13.5px；新增「LRC · 网易云音乐 / 完整歌词」入口。
  - 歌词解析过滤制作人员行：`src/lyric.rs::is_credit_line`（支持半角/全角冒号，覆盖作词、作曲、编曲、制作人、混音、母带、和声、录音、吉他、贝斯、鼓、弦乐、OP、SP、ISRC 等）。
  - 播放坞：34px 图标按钮 + 42px 播放键；循环模式为「图标 + 当前模式文字」；增加音量图标；进度滑块 10 → 11px，时间文字 10.5 → 11.5px；全部按钮 hover 反馈。
  - 发现页卡片统一为：顶部（编号 + 类型标签 + 动作 + 箭头）、中部标题、底部指标 + 迷你均衡器；标题在 11 字符处截断，避免与动作文字重叠。
  - 新增 `HoverFeedbackExt`（`src/ui/mod.rs`），统一 hover 背景反馈并应用到导航、账号卡片、列表行、播放坞、模式按钮、标题栏按钮等。
  - 修复全屏「正在播放」页重建后歌词不显示：`NowPlayingKey` 加入 `revision` 与 `entity_count`。
- **验证**：
  - `cargo fmt --check` 通过；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 共 139 个测试：137 passed、2 ignored；`cargo test -- --ignored` 2 passed。
  - 纯 Wayland 下重新运行并截图：`artifacts/screenshots/m4-polish-default.png`、`m4-polish-search.png`、`m4-polish-nowplaying.png`、`m4-polish-queue.png`、`m4-polish-library.png`、`m4-polish-playlists.png`、`m4-polish-playlist.png`、`m4-polish-vinyl.png`、`m4-polish-aurora.png`、`m4-polish-login.png`、`m4-polish-maximized.png`；全部退出码 `0`。
  - 打磨前对照：`artifacts/screenshots/m3-default.png`。

**最终完成定义（Definition of Done）：**

- 纯 Rust 工程，`Cargo.toml` 中无任何 Node.js 相关依赖或脚本。
- `cargo run --release` 启动后可直接搜索、播放网易云歌曲并听到声音。
- BOB 的视觉主题完整呈现，玻璃 UI、声波星球、频谱环、歌词均可见。
- 文档、单元测试、错误处理、README 齐全。

---

## 9. 测试与验证计划

### 9.1 自动化检查

- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`

### 9.2 单元测试

| 模块 | 测试内容 |
|---|---|
| `lyric.rs` | LRC 时间标签解析、多时间标签行、翻译对齐、根据毫秒查当前行、空歌词 |
| `visual/palette.rs` | 固定测试图片的颜色提取、过滤过暗/过亮、无封面时返回默认调色板 |
| `source/netease.rs` | 用 `tests/fixtures/*.json` 验证搜索、歌曲详情、播放地址、歌词、发现页、歌单详情、二维码状态解析；错误码映射 |
| `source/qr_login.rs` | `Set-Cookie` 解析、`name=value` 拼接、code 800/801/802/803 映射 |
| `audio/spectrum.rs` | 已知正弦波输入得到正确主频段、平滑衰减、静音归零、频段边界 |
| 播放队列逻辑 | 顺序下一首、列表循环、单曲循环、随机不立即重复、上一首历史、失败跳过与终止 |
| `state/persist.rs` | 序列化/反序列化往返、损坏文件降级、默认值 |
| 模型格式化 | 时长 `mm:ss`、播放量 `1.2万/3.4亿`、文件名清理 |

### 9.3 网络与集成测试

- `wiremock` 启动本地 mock server，通过 `NeteaseSource::with_base_url(...)` 指向它，不依赖真实外网。
- 真实接口做手动/标记测试（`#[ignore]`），不在默认 `cargo test` 中访问外网。

### 9.4 运行与视觉验收

- 目标环境：KDE Wayland（`XDG_SESSION_TYPE=wayland`，`WAYLAND_DISPLAY=wayland-1`）。
- 启动：`cargo run`（开发）/ `cargo run --release`（验收）。
- 截图：优先用 Bevy 内置 `ScreenshotManager`（`Screenshot::primary_window()` + `save_to_disk`）输出到 `artifacts/screenshots/`；Wayland 下不依赖 X11。
- 每个里程碑至少保留：发现页、搜索页、正在播放页、播放中状态截图。
- 真实播放验收：运行后搜索并播放至少 2 首可播放歌曲，核对：
  - 音频输出有声
  - 进度条时间推进
  - 频谱/极光/粒子随音频变化
  - 切歌、暂停、继续、拖动进度、音量、队列、红心可用

### 9.5 性能目标

| 指标 | 目标 |
|---|---|
| 窗口 | 1440×900 默认，最小 1120×720 |
| 帧率 | 60fps（中端独显 / 核显可在降低动态效果下稳定） |
| 启动到可交互 | 3 秒内 |
| 搜索响应 | 网络正常时 1 秒内展示结果 |
| 切歌到出声 | 已缓存歌曲 300ms 内；未缓存歌曲取决于下载速度 |
| 空闲内存 | 无硬性指标，避免每帧分配和重复加载纹理 |

---

## 10. 风险与应对

| 风险 | 影响 | 应对 |
|---|---|---|
| Bevy 0.20.1 无内置 UI 背景模糊 | 玻璃效果需自研 | 最小化 `backdrop` 模块；只做舞台层单次模糊；最差降级为半透明磨砂 + 边缘光 |
| Bevy UI 控件不完善（列表、滑块、hover、文本输入） | 交互打磨成本高 | 先搭可复用小组件库；搜索输入用官方 `TextInput + EditableText`（0.20 支持 IME） |
| Wayland 下截图/自动化受限 | 验收困难 | 使用 Bevy 内置截图导出，不依赖外部截屏工具；必要时用 KDE Spectacle 交叉验证 |
| 网易云接口为非官方公开接口，可能变动或限流 | 数据/播放失败 | 解析层集中在 `source/netease.rs`；错误分类与提示；解析 fixture 单测；手动真实接口检查 |
| 部分歌曲版权受限 | 无法播放 | 明确提示并自动下一首；不引入灰色音源 |
| 扫码登录后的写入接口（如红心同步）需要加密 | 功能缺失 | 红心默认本地保存；需要时在 Rust 中实现 weapi（AES-CBC + RSA），排在 M3 |
| rodio 无音频设备 / 解码失败 | 无声音 | 音频事件回传错误并在播放坞提示；UI 仍可用 |
| 封面 URL 为 http 或失效 | 图片不显示 | 统一升级 https；下载缓存；失败时回退默认封面 |
| 编译时间长、二进制大 | 开发迭代慢 | 开发 profile 开启 Bevy `dynamic_linking`，仅启用必要 feature；发布时间换性能优化 |
| 中文字体缺失或渲染异常 | 中文显示为方块 | 随包携带 Noto Sans SC 并附许可证；M0 首先验证中文渲染 |

---

## 11. 依赖与资源清单

### 11.1 Rust crates

| Crate | 版本基线 | 用途 |
|---|---|---|
| `bevy` | 0.20.1 | 渲染、UI、输入、窗口 |
| `bevy_embedded_assets` | 0.17.0 | 把 `assets/` 打包进二进制（release 可脱离源码目录运行；缺失时回退磁盘） |
| `rodio` | 0.23.0 | 音频解码与输出 |
| `rustfft` | 6.4.1 | FFT 频谱分析 |
| `reqwest` | 0.13.6 | 调用网易云 REST API（rustls；启用 `form`、`json`、`query`、`stream`） |
| `aes` | 0.8.4 | EAPI 登录通道的 AES-128-ECB 加密 |
| `md-5` | 0.10.6 | EAPI 登录通道的 MD5 摘要 |
| `tokio` | 1 | 异步网络任务（`rt-multi-thread`、`macros`、`sync`、`time`） |
| `rtrb` | 0.3.2 | 音频线程到频谱线程的无锁环形缓冲区 |
| `serde` / `serde_json` | 1 | 数据模型与 JSON 解析 |
| `image` | 0.25.10 | 封面解码、缩放、取色 |
| `dirs` | 7.0.0 | 配置与缓存目录（M3 持久化用） |
| `wiremock`（dev） | 0.6.5 | 数据源 HTTP mock 测试 |
| `qrcode`（M3 计划） | 0.15.0 | 登录二维码（M3 扫码登录时加入） |

### 11.2 资源

| 资源 | 来源 | 许可证 |
|---|---|---|
| 中文字体 | Noto Sans CJK SC（Regular / Medium / Bold OTF，位于 `assets/fonts/`） | SIL Open Font License 1.1 |
| UI 图标 | 项目内生成的 28 个 PNG 图标（`assets/icons/`，白色透明底，由 `ImageNode.color` 着色） | 随项目（GPL-3.0） |
| 默认封面 | 项目内生成（`assets/textures/cover_demo.png`） | 随项目 |

---

## 12. 物理特效引擎选型建议（后续扩展）

> **当前不引入物理引擎。** M0–M3 的粒子、极光、玻璃液态效果全部使用着色器或解析运动实现，开销更低、可控性更高、也不会污染核心状态。

如果后续确实需要“物体碰撞、弹簧、关节、软体、玻璃碎片”等物理特效，推荐如下：

| 场景 | 推荐 | 版本基线 | 理由 |
|---|---|---|---|
| **BOB 的 2D 舞台特效（首选）** | **`avian2d`（Avian Physics 2D）** | 0.8.0 | 原生 ECS 驱动，物理组件直接挂在 Bevy 实体上；使用与 Bevy 相同的 `glam` 数学库，不需要维护第二套物理世界；支持刚体、碰撞体、固定/距离/滑动/旋转/球窝关节、空间查询、自定义 XPBD 关节、调试渲染；0.8.0 已适配 Bevy 0.20 |
| 需要 3D 物理特效时 | `avian3d` | 0.8.0 | 与 `avian2d` 同一套 API 和设计，迁移成本低 |
| 需要最成熟、最完整的工业级物理或独立于 Bevy 的物理模拟 | `rapier2d` / `rapier3d` + `bevy_rapier2d` / `bevy_rapier3d` | bevy_rapier 0.37.0 / rapier 0.36.x | 生态最大、功能最全、久经考验；缺点是维护独立的物理世界并每帧与 Bevy 同步，使用 `nalgebra`，胶水层较重，Bevy 原生感较弱 |
| 轻量级布料、绳索、粒子弹簧 | `bevy_verlet` | 0.10.0 | 纯 Verlet 积分，适合轻量软体/布料，不必上完整物理引擎 |
| 纯视觉流体、光尘、极光 | **不需要物理引擎** | — | 用 WESL 着色器或简单解析运动（轨道、阻尼弹簧）即可，性能最优且不影响布局与输入 |

**给 BOB 的结论：后续如果需要物理特效，选 `avian2d 0.8.0`。** 典型用法：

- 玻璃面板切换时的弹性抖动、撞击回弹（距离关节 / 弹簧）
- 播放/暂停时从封面星球弹出的发光液滴或玻璃碎片（小规模刚体 + 碰撞）
- 歌词面板、播放坞的轻微惯性摆动（阻尼弹簧即可，不必上物理引擎）
- 频谱粒子在圆形边界内碰撞（`avian2d` + 自定义力场）

**接入约束：**

- 作为可选 Cargo feature（例如 `physics`）或独立 `visual/physics.rs` 模块，不进入核心播放/数据逻辑。
- 使用 Avian 默认的固定时间步（`FixedPostUpdate`），渲染层做插值。
- 仅为特效实体开启物理组件与碰撞层，避免对整个 UI 做无意义的碰撞检测。
- 只有在出现“必须碰撞/约束”的具体视觉需求时才引入；仅需漂移、呼吸、光晕时继续使用着色器。

参考：

- [Avian v0.8.0 Release](https://github.com/avianphysics/avian/releases/tag/v0.8.0)（Bevy 0.20 支持，2026-10-20）
- [Avian Physics 0.8 发布说明](https://joonaa.dev/blog/14/avian-0-8/)
- [Avian 文档：与 Rapier / bevy_rapier 的对比](https://docs.rs/avian2d/latest/avian2d/)
- [`bevy_rapier2d` 0.37.0](https://crates.io/crates/bevy_rapier2d)
- [Rapier vs Avian: Bevy physics downloads, Oct 2026](https://tensorust.com/articles/rapier-avian-bevy-physics-downloads/)

---

## 13. 已确认事项与后续待定事项

已确认并落实：

1. **方案 A**：纯 Bevy 0.20.1 + rodio + 网易云官方 REST 直连，已实现 M0 / M1。
2. 默认舞台模式为 **星云**，并保留 **黑胶 / 极光**（后两者在 M2 接入）。
3. **版权受限歌曲仅提示并自动跳过**，不做任何灰色音源解锁；已在 M1 真实运行验证。
4. 红心先做 **本地收藏**；网易云红心同步作为 M3 可选项。

M0–M3 已全部完成。后续可选增强（不在本次交付内）：

1. 网易云红心写回（需在 Rust 中实现 weapi：AES-CBC + RSA 公钥加密）。
2. HDR 相机与 Bloom 后处理（当前为 `Bgra8UnormSrgb` 非 HDR 管线）。
3. 歌词翻译展示、点击歌词跳转、搜索历史持久化。
4. Windows / macOS 构建与运行验证。
5. 真实账号下的扫码确认（803）与私密歌单访问回归测试。

---

## 14. 变更记录

| 版本 | 日期 | 变更 |
|---|---|---|
| v0.1 | 2027-01-02 | 初稿：从 Tauri + Web 方案切换为 Bevy 0.20.1 纯 Rust 方案；移除 Node.js 第三方 API 项目，改为直接调用网易云官方 REST 接口；确定「声波星云」视觉方向与 M0–M3 里程碑 |
| v0.2 | 2027-01-02 | 增补“物理特效引擎选型建议”：首选 `avian2d 0.8.0`，备选 `bevy_rapier2d 0.37.0`，纯视觉特效不入物理引擎；明确当前 M0–M3 不引入物理依赖 |
| v0.3 | 2027-01-02 | 记录 M0 完成情况：实际采用 1/5 与 1/10 两级离屏模糊（玻璃 5-tap 采样），更新渲染管线描述与验收记录、截图证据、测试结果 |
| v0.4 | 2027-01-02 | 记录 M1 完成情况：纯 Rust 直连网易云官方 REST、rodio 播放、真实 FFT 频谱、歌词同步、封面取色、搜索/发现/歌单界面与自动跳过；更新实际目录结构、依赖清单、M1 验收记录与后续待定事项 |
| v0.5 | 2027-01-02 | 记录 M2 完成情况：歌单搜索 Tab、正在播放全屏页、音乐库、播放队列抽屉、星云/黑胶/极光三模式、程序化光尘粒子、调色饱和度增强、快捷键扩展、M2 验收记录与未完成事项 |
| v1.0 | 2027-01-02 | 记录 M3 完成情况：扫码登录、Cookie 会话与 0600 session.json、账号资料、网易云歌单、state.json/session.json 持久化与启动恢复、登录态失效清理、降低动态效果开关；补充 M3 验收记录与最终取舍 |
| v1.1 | 2027-01-02 | 修复扫码登录提示「服务不可用」：二维码登录改用 EAPI 客户端通道并带 `chainId`，旧通道回退；风控码（-462/-460/8810/8821 等）明确提示；新增手动导入 Cookie 兜底；普通 API 请求登录后自动补充 `os=pc; appver=...` |
| v1.2 | 2027-01-02 | 修复最大化 UI 错乱：新增 `LayoutSlot` / `sync_layout` 响应式布局与 `--window-size` 参数；新增自绘玻璃标题栏（无边框窗口、拖动、最大化/还原、最小化、关闭、边缘缩放热区），舞台中心更新为 `(-56, 77)` |
| v1.3 | 2027-01-02 | 视觉精致度提升：统一 28 个图标、增加 Medium 字重与对比度调整、右侧面板 7 行居中歌词 + 封面缩略图、过滤歌词 credits、播放坞与发现页卡片重排、hover 反馈、修复全屏歌词重建后不显示 |
