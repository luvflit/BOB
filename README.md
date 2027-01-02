# BOB

**BOB** 是一个用 Rust（[Bevy 0.20.1](https://bevy.org)）构建的网易云音乐桌面播放器，视觉主题为 **「声波星云 / Sonic Nebula」**：把正在播放的歌变成一颗悬浮在深空里的声波星球，玻璃面板只是浮在星球上方的仪表。

- **纯 Rust**：不依赖 Node.js、npm 或 WebView；网易云数据直接走官方 REST 接口。
- **原生 Wayland**：在 `DISPLAY` 未设置、仅 `WAYLAND_DISPLAY=wayland-1` 的环境下验证通过。
- **真实音频播放**：rodio 解码并播放网易云返回的 MP3。
- **真实频谱**：PCM 采样 → 2048 点 FFT → 32 个对数频段，驱动星环、极光与星球。
- **玻璃 UI**：两级离屏模糊（1/5、1/10）采样真实舞台背景，叠加 SDF 圆角、边缘折射、色散与边缘高光。
- **完整播放器**：发现、搜索（单曲/歌单）、歌单详情、正在播放、同步歌词、音乐库、播放队列、扫码登录、账号歌单、本地持久化。

![BOB：发现页播放中（打磨后）](artifacts/screenshots/m4-polish-default.png)

## 当前状态

**v1.0：M0–M3 全部完成。**

### 视觉精致度提升（v1.3，最新）

针对“界面不够精致”的反馈，完成了第一轮系统性打磨：

- **统一图标体系**：新增 `assets/icons/` 下 28 个 64×64 白色透明底 PNG 图标，由 `src/ui/icons.rs` 的 `IconLibrary` / `Icon` 统一管理，并用 `ImageNode.color` 着色。
  - 覆盖：导航（发现/搜索/正在播放/音乐库）、喜欢/历史、降低动态效果、上一首/播放/暂停/下一首、循环/单曲循环、音量、歌词、队列、返回/前进、刷新、用户、云、最小化/最大化/还原/关闭等。
  - 移除了全部作为图标使用的文字字符（`发/搜/播/库/喜/近/|◀/▶|/词/≡/×/♥` 等）。
  - 播放键、红心、循环模式图标随状态实时切换。
- **字体与对比度**：新增 Noto Sans CJK SC **Medium** 字重（共 Regular / Medium / Bold 三个字重）。
  - 次要文字不透明度 `0.66 → 0.72`
  - 辅助文字 `0.45 → 0.58`
  - 弱提示 `0.30 → 0.44`
  - 面板上辅助文字对比度由约 `3.62:1` 提升到约 `4.87:1`（AA 通过）
  - 按钮、标签、导航非激活态改用 Medium；标题保留 Bold。
- **右侧「正在播放」面板重排**
  - 增加 64×64 圆角封面缩略图（与播放坞共享同一封面材质）
  - 歌词区从 5 行扩展到 7 行，当前句固定居中（slot 3），当前句 20px Bold + 青色竖条，邻近句 15px Medium，其它句 13.5px
  - 过滤作词 / 作曲 / 编曲 / 制作人 / 混音 / 母带等 credits 行（`src/lyric.rs::is_credit_line`），不再把元数据当歌词
  - 增加「LRC · 网易云音乐 / 完整歌词 ›」入口
- **底部播放坞重做**
  - 统一的 34px 图标按钮（上一首 / 下一首 / 歌词 / 队列）与 42px 播放键
  - 循环模式改为「图标 + 当前模式文字」胶囊
  - 增加音量图标；进度条滑块从 10px 增至 11px，时间文字提升到 11.5px
  - 全部主要按钮增加 hover 反馈
- **发现页卡片统一结构**
  - 顶部：编号 + 类型标签（每日推荐 / 推荐歌单）+ 动作 + 箭头图标
  - 中部：标题
  - 底部：指标描述 + 迷你均衡器
  - 三张卡片语义一致，不再出现“新歌卡片显示歌名、歌单卡片显示播放量”的混搭
  - 窄宽度下按 11 字符截断，避免标题与动作文字重叠
- **完整歌词页修复**：全屏「正在播放」页在重建后能正确填充 7 行歌词（`NowPlayingKey` 纳入 revision 与实体数量），并随当前句滚动。
- **hover 反馈**：侧边栏导航、迷你入口、账号卡片、播放坞控制、列表行、模式按钮、标题栏按钮均加入 hover 背景变化。
- 本轮的“前 / 后”对照可查看 `artifacts/screenshots/m3-default.png`（打磨前）与 `artifacts/screenshots/m4-polish-default.png`（打磨后）。

| 里程碑 | 状态 | 主要内容 |
|---|---|---|
| M0 视觉垂直切片 | ✅ | Bevy 原生窗口；极光背景、封面星球、声波星环；采样真实舞台背景的玻璃 UI；随包中文字体；Wayland 原生截图 |
| M1 数据与播放 | ✅ | 纯 Rust 直连网易云 REST；发现页、搜索、歌单详情；音频缓存与 rodio 播放；真实 FFT 频谱；自动跳过版权受限歌曲 |
| M2 完整界面与体验 | ✅ | 歌单搜索 Tab；正在播放全屏页；音乐库；播放队列抽屉；星云/黑胶/极光三模式；程序化光尘粒子；完整空/加载/错误状态 |
| M3 登录与打磨 | ✅ | 扫码登录；Cookie 会话；账号资料；网易云歌单；`state.json` / `session.json` 持久化与启动恢复；登录态失效清理；降低动态效果开关 |

### M3 新增内容

- **扫码登录**
  - 优先走新版 EAPI 客户端通道：`POST https://interfacepc.music.163.com/eapi/login/qrcode/unikey`（`type=3`，带客户端指纹 header、AES-128-ECB + PKCS#7 加密），失败时回退旧版 `music.163.com/api/login/qrcode/*` 表单接口
  - 二维码 URL 带新版 `chainId`：`https://music.163.com/login?codekey=<unikey>&chainId=v1_unknown-..._web_login_<ms>`
  - 本地用 `qrcode` 生成二维码纹理
  - 每 2 秒轮询登录状态：800 二维码已过期（可刷新）、801 等待扫码、802 已扫码待确认、803 登录成功
  - 803 时合并响应头 `Set-Cookie` 与响应体 `cookie`，剔除 `Max-Age` / `Expires` / `Path` 等属性
  - 风控码 `-462 / -461 / -460 / 450 / 460 / 8810 / 8821` 及 HTTP 403 / 429 / 503 会明确提示「登录触发安全风控，请稍后重试或手动导入 Cookie」，而不是笼统的“服务不可用”
  - **手动导入 Cookie 兜底**：弹窗内可直接粘贴 `MUSIC_U=...; __csrf=...`（也支持带 `Cookie:` 前缀、带属性、或只粘贴 `MUSIC_U` 的值），点击「使用 Cookie 登录」或按 Enter 校验；校验成功即写入会话并加载歌单
  - 登录弹窗：未登录显示二维码、状态、过期刷新与重试；已登录显示账号资料与「退出登录」
  - 侧边栏账号卡片实时显示昵称 / 会员类型，或「未登录 · 扫码登录网易云音乐」
- **账号资料**：`/api/w/nuser/account/get` → 用户 ID、昵称、头像（统一升级 https）、VIP 类型
- **网易云歌单**：`/api/user/playlist` → 音乐库「网易云歌单」Tab，显示歌单名、创建者、曲目数、播放量；支持刷新、点击进入详情并播放
- **本地持久化**
  - `~/.config/bob/state.json`：音量、静音、循环模式、舞台模式、降低动态效果、红心歌曲、最近播放（最多 50 首）、播放队列、当前曲目索引
  - `~/.config/bob/session.json`：登录 Cookie、账号资料；Linux 权限 `0600`
  - 变化后 0.8 秒防抖写入（临时文件 + 原子重命名）；退出时监听 `AppExit` 立即写入
  - 启动恢复：恢复红心、最近播放、队列、当前歌曲信息、音量、舞台模式；恢复当前歌曲封面与歌词，但**不自动播放**
  - 启动时若存在 `session.json` 会调用账号接口校验；无效则清除会话并提示重新登录
  - 损坏的 `state.json` 备份为 `state.json.bak` 并使用默认值
- **降低动态效果**：侧边栏开关；开启后动画时间放慢到 20%，真实频谱不再驱动舞台，使用静态低值
- **响应式布局**：窗口缩放 / 最大化时自动重算所有面板位置与尺寸（`sync_layout`）
  - 侧边栏、搜索框、状态胶囊贴合左右边距
  - 右侧「正在播放 / 队列」列固定贴右（宽 340），高度随窗口拉伸
  - 左侧内容区与发现页卡片横向铺满右侧列之前的空间
  - 播放坞贴底拉伸；舞台星球世界坐标恒为 `(-56, 77)`，始终居中于左侧舞台区（内容从 40px 标题栏下方 y=52 开始）
- **自定义玻璃标题栏**
  - 窗口关闭桌面环境默认装饰（`decorations: false`），顶部为 40px 高的自绘玻璃标题栏
  - 左侧显示 BOB 标志、品牌名与「声波星云 · Sonic Nebula」
  - 标题栏空白处按住可拖动窗口；双击切换最大化 / 还原
  - 右侧为自绘的最小化、最大化/还原、关闭按钮（关闭走 Bevy `AppExit`，会触发退出前存档）
  - 无边框窗口四周提供透明缩放热区（上 / 下 / 左 / 右 + 四角），通过 `start_drag_resize` 调整窗口大小
- **版本**：`BOB v1.0 · 声波星云`

### 保留的 M0–M2 能力

- 官方 REST 直连（`reqwest 0.13.6`）：搜索歌曲、搜索歌单、歌曲详情、发现页（新歌 / 推荐歌单）、歌单详情、播放地址（v1 + 回退）、歌词
- rodio 0.23 音频线程：播放 / 暂停 / 继续 / 跳转 / 音量 / 自然播完 / 无设备错误处理
- 真实 FFT 频谱（`rustfft` + `rtrb` 无锁环形缓冲区）
- 列表循环 / 单曲循环 / 顺序播放；版权受限自动下一首；连续失败到队列长度后停止
- 搜索单曲 / 歌单双 Tab，热门搜索词，加载骨架、空态、错误重试
- 正在播放全屏页：7 行歌词窗口（当前句居中高亮）、进度条、播放控制、红心、循环模式、舞台模式
- 音乐库：我喜欢的音乐、最近播放、网易云歌单
- 播放队列抽屉：跳转、单曲移除、清空待播、空态
- 星云 / 黑胶 / 极光舞台模式
- 封面缓存、5 色调色板提取与平滑换色
- 快捷键：`Space` 播放/暂停、`←/→` ±5 秒、`Q` 队列、`M` 静音、`Ctrl/Cmd+K` 聚焦搜索、`Esc` 逐级关闭/返回

## 截图

| 正在播放全屏页 | 播放队列抽屉 |
|---|---|
| ![正在播放](artifacts/screenshots/m4-polish-nowplaying.png) | ![播放队列](artifacts/screenshots/m4-polish-queue.png) |

| 音乐库（我喜欢的音乐） | 搜索并播放 |
|---|---|
| ![音乐库](artifacts/screenshots/m4-polish-library.png) | ![搜索并播放](artifacts/screenshots/m4-polish-search.png) |

| 搜索歌单 Tab | 歌单详情（热歌榜） |
|---|---|
| ![搜索歌单](artifacts/screenshots/m4-polish-playlists.png) | ![歌单详情](artifacts/screenshots/m4-polish-playlist.png) |

| 黑胶模式 | 极光模式 |
|---|---|
| ![黑胶模式](artifacts/screenshots/m4-polish-vinyl.png) | ![极光模式](artifacts/screenshots/m4-polish-aurora.png) |

| 扫码登录（真实接口，等待扫码） | 最大化（1706×993 逻辑像素） |
|---|---|
| ![扫码登录](artifacts/screenshots/m4-polish-login.png) | ![最大化](artifacts/screenshots/m4-polish-maximized.png) |

历史阶段截图：`artifacts/screenshots/m0.png`、`m1-*.png`、`m2-*.png`、`m3-*.png`、`m4-polish-*.png`。

## 运行

```bash
# 直接运行（打开 BOB 窗口）
cargo run

# 发布模式（已通过 cargo build --release 验证）
cargo run --release

# 运行测试
cargo test

# 真实网络 + 真实音频设备冒烟测试（需要联网与声卡）
cargo test -- --ignored
```

### 命令行参数

| 参数 | 说明 |
|---|---|
| `--screenshot <path>` | 暖机后由 Bevy 内置截图导出 PNG 并退出 |
| `--warmup-frames <n>` | 截图前至少等待的帧数（默认 45） |
| `--screenshot-after <seconds>` | 截图前至少等待的秒数（与 `--warmup-frames` 同时满足） |
| `--exit-after <seconds>` | 运行指定秒数后输出 `BOB_STATUS` 并退出（冒烟测试） |
| `--window-size <WxH>` | 指定初始窗口逻辑尺寸（默认 `1440x900`，例如 `1706x1066`、`1920x1200`） |
| `--search <keyword>` | 启动后立即搜索该关键词（单曲 + 歌单） |
| `--play-first` | 搜索结果或发现页数据就绪后自动播放第一首 |
| `--play-ids <id,id,...>` | 拉取指定歌曲并按顺序播放（用于验证自动跳过等） |
| `--playlist <id>` | 启动后直接打开指定歌单 |
| `--after-play <scene>` | 播放成功后切换场景：`queue`、`nowplaying`、`library-liked`、`library-recent`、`library-cloud`、`search-playlists`、`vinyl`、`aurora` |
| `--open-login` | 启动后打开扫码登录弹窗 |
| `--import-cookie <cookie>` | 启动后直接校验并导入 Cookie（扫码受限时的兜底；例如 `'MUSIC_U=...; __csrf=...'`） |

示例：

```bash
# 搜索「起风了」并播放第一首，10 秒后退出
cargo run -- --search 起风了 --play-first --exit-after 10

# 纯 Wayland 下打开扫码登录弹窗并截图
env -u DISPLAY WAYLAND_DISPLAY=wayland-1 XDG_SESSION_TYPE=wayland \
  cargo run -- --open-login \
  --screenshot artifacts/screenshots/m3-login.png \
  --warmup-frames 150 --screenshot-after 3.8

# 使用独立配置目录，避免污染真实配置
BOB_CONFIG_DIR=/tmp/bob-demo \
  cargo run -- --search 起风了 --play-first --after-play queue --exit-after 10

# 版权受限自动跳过验证：第一首无直链，第二首正常播放
cargo run -- --play-ids 28815250,1330348068 --exit-after 10
```

### 发布产物说明

`assets/` 下的字体、着色器和默认封面通过 `bevy_embedded_assets 0.17.0` 打包进二进制（`PluginMode::ReplaceAndFallback` 指向 `assets`），因此 release 可执行文件可以脱离源码目录直接运行；找不到嵌入资源时会回退到磁盘上的 `assets/`，便于开发时热更新。

### 配置与缓存路径

| 路径 | 内容 |
|---|---|
| `~/.config/bob/state.json` | 收藏、最近播放、队列、当前索引、音量、循环模式、舞台模式、降低动态效果 |
| `~/.config/bob/session.json` | 网易云登录 Cookie、账号资料（Linux 权限 0600） |
| `~/.cache/bob/audio/<song_id>.mp3` | 音频缓存 |
| `~/.cache/bob/covers/<hash>.img` | 封面缓存 |

可以用环境变量 `BOB_CONFIG_DIR` 与 `BOB_CACHE_DIR` 覆盖目录；`BOB_NETEASE_BASE_URL` 可以指向代理或测试服务。

## 界面操作说明

- **搜索**：在顶部搜索框输入关键词按 `Enter`，或点击搜索页热门搜索词；在「单曲 / 歌单」Tab 间切换。
- **播放**：点击搜索结果、歌单曲目、音乐库条目、队列条目或发现页卡片。
- **播放坞**：红心、上一首、播放/暂停、下一首、点击进度条跳转、点击音量条调节、循环模式、`词` 打开正在播放页、`≡` 打开播放队列。
- **正在播放页**：7 行同步歌词、进度拖动、播放控制、红心、循环模式、舞台模式切换。
- **音乐库**：我喜欢的音乐 / 最近播放 / 网易云歌单。
- **登录**：点击左下角账号卡片打开登录弹窗；扫码成功后卡片显示昵称与会员类型，点击可查看账号或退出登录。
- **降低动态效果**：侧边栏对应开关，状态会随 `state.json` 持久化。

## 扫码登录提示「服务不可用 / 风控」怎么办

网易云会对第三方扫码登录做风控（常见业务码 `-462`、`-460`、`8810`、`8821`，或 HTTP 403 / 429 / 503）。BOB 已做以下处理：

1. **默认走新版 EAPI 客户端通道**（`interfacepc.music.163.com`，带客户端指纹与 `chainId`），旧 API 作为回退。
2. 命中风控码时不再显示笼统的“服务暂时不可用”，而是提示「登录触发安全风控，请稍后重试或手动导入 Cookie」。
3. **兜底方案：手动导入 Cookie**
   - 在浏览器打开 <https://music.163.com> 并登录（关闭代理/VPN，使用与手机相同的网络更稳）。
   - 打开开发者工具 → Application / 存储 → Cookies → `https://music.163.com`，复制 `MUSIC_U` 的值（以及 `__csrf`，可选）。
   - 回到 BOB 登录弹窗，在「扫码被风控？手动导入 Cookie」输入框中粘贴，例如：
     ```text
     MUSIC_U=你的值; __csrf=你的值
     ```
     也可以直接粘贴浏览器的整段 Cookie（带 `Cookie:` 前缀或 `Path=/` 等属性也可以，BOB 会自动清理），或只粘贴 `MUSIC_U` 的值。
   - 点击「使用 Cookie 登录」或按 `Enter`。校验成功后会写入 `~/.config/bob/session.json` 并同步你的网易云歌单。
4. 这属于网易云服务端的限制，稍后重试、关闭代理/VPN、切换网络也可能恢复正常。

## 验证结果（2027-01-02）

```text
cargo fmt --check                                       通过
cargo clippy --all-targets -- -D warnings              通过
cargo test                                               139 个测试：137 passed，2 ignored（真实网络/真实声卡）
cargo test -- --ignored                                 2 passed（含真实 EAPI 二维码 key 获取与 801 轮询）
cargo build --release                                   成功
```

**真实网络 + 音频 + 频谱**（`DISPLAY` 未设置、仅 Wayland，退出码 `0`）：

```bash
env -u DISPLAY WAYLAND_DISPLAY=wayland-1 XDG_SESSION_TYPE=wayland \
  cargo run -- --search 起风了 --play-first --exit-after 10
```

- 歌单搜索「起风了」成功：24 个（共 317 个）
- 发现页数据已加载：10 首新歌，8 个推荐歌单
- 搜索「起风了」成功：30 首（共 329 首）
- 音频已准备：`song_id=1330348068 bitrate=320000 trial=false`
- `BOB_STATUS`：`playback=Playing position_ms=9335 spectrum_energy=0.2922`，16 个显示频段非零
- 退出码 `0`

**版权受限自动跳过**（`--play-ids 28815250,1330348068 --exit-after 10`，退出码 `0`）：

- `准备音频失败: song_id=28815250 [unavailable] 版权受限，暂时无法播放`
- 自动播放 `song_id=1330348068`（《起风了》）
- `BOB_STATUS`：`playback=Playing position_ms=9210 spectrum_energy=0.2409`

**真实音频控制**（`cargo test live_audio_and_spectrum_smoke -- --ignored --nocapture`）：

- 播放中：`position_ms=2465`，`energy=0.2893`
- 暂停：`pos=2470 later=2470`（进度停止）
- 继续：`position_ms=3145`
- 跳转 60 秒：`position_ms=60465`
- 退出码 `0`

**扫码登录（真实接口）**：

- `--open-login` 在纯 Wayland 下通过 EAPI 客户端通道获取真实 `unikey`，生成带 `chainId` 的二维码并显示（`artifacts/screenshots/m3-login.png`）
- `cargo test -- --ignored` 中 `live_netease_smoke` 真实调用 EAPI 的 `qr_key_eapi` + `qr_check_eapi` 并返回未扫码状态（801/802/800 之一，不要求手机扫码）
- 真实手机扫码确认（803）未在无账号环境下执行；若网易云对扫码触发风控，可改用弹窗内的「手动导入 Cookie」

**扫码登录（本地 mock 验证完整 803 链路）**：

- 首次轮询返回 801，第二次返回 803 + `Set-Cookie: MUSIC_U=mock; __csrf=mockcsrf`
- 日志：「扫码登录成功，正在获取账号资料」→「账号已加载：小波 (UID 10001)」→「已加载 3 个网易云歌单」
- `session.json` 权限 `0600`，包含 Cookie 与账号资料
- 重启后 `--after-play library-cloud` 进入歌单 Tab 并成功播放（“小波”与歌单为本地 mock 测试数据）
- 手动导入 Cookie 兜底（同一本地 mock）：`--import-cookie 'MUSIC_U=mock; __csrf=mockcsrf' --exit-after 6` → 日志「Cookie 登录成功：小波 (UID 10001)」「已加载 3 个网易云歌单」，退出码 `0`

**本地持久化**（`BOB_CONFIG_DIR=/tmp/bob-cfg-persist`）：

- 第一次运行：`--search 起风了 --play-first --after-play library-liked --exit-after 6`
  - 生成 `state.json`：`liked=1`、`recent=1`、`queue=30`、`current_index=0`
- 第二次运行（同配置目录，无参数）：
  - `BOB_STATUS`：`song_id=1330348068 song_name="起风了" playback=Idle position_ms=0 duration_ms=325868 bitrate=0 trial=false queue_len=30 liked=1`
  - 界面恢复封面、歌词、红心计数与队列；不自动播放
- 无效 Cookie 启动清理：写入 `MUSIC_U=invalid-cookie-value` 后启动，日志出现「登录态无效或已失效」，`session.json` 被删除，退出码 `0`

**Release 二进制**（从 `/tmp` 运行，验证内嵌资源与独立运行）：

```bash
cd /tmp && BOB_CONFIG_DIR=/tmp/bob-cfg-release-final \
  /home/flit/文档/默认项目/BOB/target/release/bob --search 起风了 --play-first --exit-after 8
```

- 无资源缺失错误；`BOB_STATUS`：`playback=Playing position_ms=7415 spectrum_energy=0.3090`
- 退出码 `0`

**M2 各场景截图**（纯 Wayland、Bevy 内置截图、2592×1620、退出码 `0`）详见 `docs/DESIGN.md` 第 8 节 M2 验收记录。

## 已知限制与取舍

- **红心仅本地保存**：未实现网易云红心写回（需 weapi 加密），账号歌单中的「我喜欢的音乐」可通过歌单详情读取。
- **真实扫码 803 未用真实账号验证**：真实接口已验证 `qr_key` 与 801 轮询；803 → Cookie → 账号 → 歌单流程使用本地 mock 验证。
- **Bloom / HDR 未启用**：发光感由着色器渐变与叠加实现，当前为非 HDR 管线。
- **歌词**：当前显示原文并同步高亮；翻译已解析但 UI 未展示，点击歌词跳转未实现。
- **搜索历史**：未持久化。
- **平台**：仅在 Linux（KDE Wayland）上构建和运行验证；未在 Windows / macOS 上测试。
- **列表数量**：搜索结果固定展示前 8 首、歌单曲目前 10 首；全部条目仍会进入播放队列，未实现虚拟滚动。

## 项目结构

```text
.
├── Cargo.toml
├── Cargo.lock
├── README.md
├── docs/
│   └── DESIGN.md                  # 设计文档（v1.0，含 M0–M3 验收记录）
├── assets/
│   ├── fonts/                     # Noto Sans CJK SC（Regular / Medium / Bold）+ OFL.txt
│   ├── icons/                     # 28 个 64×64 白色透明底图标（ImageNode 着色）
│   ├── shaders/
│   │   ├── abyss.wesl             # L0 深空极光背景 + 程序化光尘
│   │   ├── orb.wesl               # L1 封面星球 / 黑胶唱片
│   │   ├── spectrum_ring.wesl     # L2 声波星环
│   │   ├── glass.wesl             # 玻璃 UI 材质
│   │   └── cover_thumb.wesl       # 圆角封面缩略图
│   └── textures/cover_demo.png    # 默认示例封面
├── src/
│   ├── main.rs                    # App 组装、窗口、资源初始化、SystemSet 顺序
│   ├── cli.rs                     # 命令行参数（截图 / 自动化 / 场景）
│   ├── sets.rs                    # BobSet：Input → SourceEvents → AudioEvents → Cover → UiSync → Visual
│   ├── format.rs                  # 时长/播放量/截断工具
│   ├── lyric.rs                   # LRC 解析与当前行定位
│   ├── persist.rs                 # state.json / session.json、自动保存、退出写入
│   ├── qr.rs                      # 扫码登录二维码纹理生成
│   ├── screenshot.rs              # Bevy 内置截图、BOB_STATUS、退出
│   ├── audio/
│   │   ├── mod.rs                 # AudioService、rodio 引擎、TapSource
│   │   └── spectrum.rs            # FFT、32 频段、平滑/能量/节拍
│   ├── source/
│   │   ├── mod.rs                 # SourceService、SourceCommand/SourceEvent、后台 worker
│   │   ├── netease.rs             # 网易云官方 REST 客户端、EAPI/旧通道登录、账号/歌单解析
│   │   ├── eapi.rs                # EAPI 请求加密（AES-128-ECB + MD5），OpenSSL 参考向量单测
│   │   ├── cache.rs               # 音频/封面缓存与媒体域名校验
│   │   ├── error.rs                # SourceError 分类与中文提示
│   │   └── models.rs              # Song / Playlist / Account / HomeData / Lyric 等
│   ├── state/
│   │   └── mod.rs                 # AppState、队列/自动跳过/登录/动作函数/自动化场景
│   ├── ui/
│   │   ├── mod.rs                 # UI 插件、组件标记、通用工具、HoverFeedbackExt
│   │   ├── icons.rs               # Icon 枚举、IconLibrary、icon() 辅助函数
│   │   ├── shell.rs               # 侧边栏、搜索框、正在播放面板、播放坞、Toast、登录遮罩
│   │   ├── dynamic.rs             # 发现、搜索、歌单、正在播放页、音乐库、队列、登录弹窗
│   │   ├── sync.rs                # 事件消费、输入、快捷键、标签/歌词/导航/登录状态同步
│   │   └── theme.rs               # 颜色 Token
│   └── visual/
│       ├── mod.rs                 # 视觉插件、逐帧动画（真实频谱/调色板/舞台模式/降低动态）
│       ├── backdrop.rs            # 两级离屏模糊、窗口缩放同步
│       ├── cover.rs               # 封面解码、缓存、调色板更新
│       ├── glass.rs               # GlassMaterial / CoverThumbMaterial / 预设
│       ├── palette.rs             # 默认调色板、封面取色、调色板过渡
│       └── stage.rs               # 极光/星球/星环材质与实体
├── tests/fixtures/                # 真实接口响应样本（JSON）
└── artifacts/screenshots/         # m0.png、m1-*.png、m2-*.png、m3-*.png、m4-polish-*.png
```

## 文档

- [设计文档（docs/DESIGN.md）](docs/DESIGN.md) — 目标、视觉设计、架构、网易云接口清单、里程碑、测试计划、M0–M3 验收记录与风险。
- **字体**：Noto Sans CJK SC，SIL Open Font License 1.1，许可证见 `assets/fonts/OFL.txt`。
- **项目许可证**：GNU General Public License v3.0，全文见 [`LICENSE`](LICENSE)。
- **非官方声明**：BOB 是非官方的个人学习 / 研究项目，与网易云音乐及其关联公司没有关联、授权或背书；接口与内容版权归网易云音乐所有。
