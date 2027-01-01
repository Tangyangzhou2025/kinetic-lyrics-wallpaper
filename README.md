# Kinetic Lyrics · Wallpaper Engine 动态歌词壁纸

## 🎬 演示视频

<video controls poster="https://tangyangzhou2025.github.io/kinetic-lyrics-wallpaper/demo-poster.jpg" width="100%">
  <source src="https://tangyangzhou2025.github.io/kinetic-lyrics-wallpaper/demo.mp4" type="video/mp4">
</video>

[![点击播放演示视频](https://tangyangzhou2025.github.io/kinetic-lyrics-wallpaper/demo-poster.jpg)](https://tangyangzhou2025.github.io/kinetic-lyrics-wallpaper/demo.mp4)

▶ **在线播放：** [点此直接在浏览器播放演示视频](https://tangyangzhou2025.github.io/kinetic-lyrics-wallpaper/demo.mp4)（1080p / 60 fps，约 38 MB）

> 原视频约 125 MB，超过 GitHub 单文件 100 MB 的限制，仓库中为压缩后的 1080p 演示版本；GitHub 仓库页不直接预览大视频，因此通过 GitHub Pages 提供在线播放。

这是一个给 **Wallpaper Engine** 使用的网页壁纸：**网页部分就是歌词壁纸本身（`index.html`）**，负责把正在播放的歌曲变成会动的歌词画面；附带一个 Rust 音频助手，让直接用 **Edge / Chromium** 打开同一张歌词网页时，也能识别播放器、取封面、代理歌词接口并接收系统音频频谱。

> 说明：下文“网页代码”都指壁纸网页 `index.html`，不是普通网站；Wallpaper Engine 里音频律动由壁纸引擎原生接口提供，音频助手主要服务浏览器独立打开、媒体来源识别和歌词跨域代理。

## 仓库文件

| 文件 | 作用 |
| --- | --- |
| `demo.mp4` | **演示视频（置顶）**：壁纸实际播放效果，1080p / 60 fps，约 38 MB |
| `demo-poster.jpg` | 演示视频封面图（README 顶部点击播放用） |
| `index.html` | **壁纸网页主体**：单文件 HTML + CSS + JavaScript，包含歌词动画、构图、转场、镜头、音频律动、情绪配色、背景、封面、设置小窗、本地歌曲和助手连接 |
| `project.json` | Wallpaper Engine 项目配置：`type: "web"`，`supportsaudioprocessing: true` |
| `audio-source-helper-rs/src/main.rs` | Rust 音频助手源码（v0.5.0） |
| `audio-source-helper-rs/Cargo.toml` / `Cargo.lock` | Rust 依赖与发布编译配置 |
| `停止音频助手.bat` | 一键结束 `audio-source-helper.exe` 进程 |
| `.gitignore` | 忽略 `target/` 和本地编译出的 exe |

---

# 一、壁纸网页 `index.html` 代码拆解

`index.html` 从上到下按注释分成若干功能区，下面按模块拆开说明。

## 1. 页面结构与视觉层（HTML / CSS）

| 区域 | 作用 |
| --- | --- |
| `#bg` | 主背景层：按背景模式显示专辑封面、纯色、渐变、流动渐变或动态色块 |
| `#anim` / `<canvas>` | 动态背景色块、流动渐变等 Canvas 动画 |
| `#shade` / `--dim` | 整体压暗层，数值由设置里的“整体压暗”控制，不影响歌词内容 |
| `#uimg` / `#uvid` | 自定义背景图片 / 视频层；`--uimgDim` 是基础压暗，播放时再叠加一层额外压暗 |
| `#stage` | 主歌词舞台；每个词元素 `.u`、每行容器 `.grp`、镜头层 `.cam` 都在这里 |
| `#mgl` / `#mgpan` / `#mgtop` | Motion Graphics 整行动效的独立画布：主元素层、平移层、顶层装饰 |
| `#ribbon` / `#rRib` | 歌词条：右侧显示当前行前后的歌词预览 |
| `#echo` | 回声副屏：大封面 + 歌名/艺人 + 下一句歌词的画面 |
| `#info` / `#ticker` / `#artBox` | 左下角歌曲信息、进度条、专辑封面（无封面显示音符占位） |
| `#sync` | 右下角同步工具按钮排：提前/延后、重置、重载、隐藏歌词、设置、选择本地歌曲 |
| `#settingsWin` | 设置小窗，由 `#sync` 行里的“设置”按钮打开 |
| `.reg` / `#scene` | 多屏/分屏区域计算与文字安全区容器 |
| `html.inv` | 反色显示模式，用于透明屏等场景；封面图层保持原色 |

## 2. 歌词文字排版与构图

| 函数 / 常量 | 作用 |
| --- | --- |
| `measure()` | 用 Canvas 测量每个词/文字在指定字体、字号下的宽高，供后续布局使用 |
| `compose()` | 把一行歌词的文字单元分配到屏幕安全区：防重叠、缩放、居中、边界收拢 |
| `COMPS` | 30 多种构图方案，例如 `flow`（海报流）、`hero`（大标题）、`zigzag`、`cross`、`frame`、`tower`、`chaos`、`stack`、`scatter`、`diag`、`stair`、`column`、`split`、`grid`、`arc`、`pyramid`、`wave`、`spiral`、`ring`、`headline`、`typewriter`、`ransom` 等 |
| `layoutFor()` | 根据词数、语言、是否有逐词时间、当前段落和用户设置，从构图库与 Motion Graphics 构图库中选出当前行布局 |
| `declutter()` | 对相互重叠的文字单元做位移排布，保证一行歌词可读 |
| `inScreen()` / `regionRect()` / `sceneOf()` | 计算当前屏幕/分屏中的歌词区域；多显示器时每块屏幕独立布局 |
| `S.lineCtx` | 当前行的上下文：行号、重复次数、距离上一句/下一句的间隔、是否副歌、是否是段首/段尾、ad-lib 等 |

## 3. 逐词歌词动画与转场

| 函数 / 选择器 | 作用 |
| --- | --- |
| `wordTimes()` | 根据行时长和词长，把这一行的时间分配给每个词，生成逐词入场时间 |
| `build()` | 创建一行歌词 DOM：每个视觉单元 `.u` 有初始变换（`from`）和最终位置（`final`），创建 `.box → .exit → .cam` 镜头层级 |
| `showLine()` | 切换到某一行歌词：准备上下文、选择构图/MG 路线、构建 DOM，并把上一行 `retire()` 退场 |
| `retire()` | 回收旧歌词行，触发退场动画、清理 Canvas/Stream 状态 |
| `THEMES` + `.t-*` CSS | 20 多种入场/退场转场主题：`slam`、`drop`、`zoom`、`spin`、`fade`、`wipe`、`rise`、`glitch`、`pop`、`gravity`、`carry`、`collide`、`flip`、`swing`、`stretch`、`squash`、`rubber`、`skew`、`fly`、`orbit`、`split`、`iris`、`cascade`、`wave` 等 |
| `fallOut()` | 坠落式退场，逐词带随机横移、旋转、加速下落 |
| `clearClashes()` / `lineOverlap()` | 新一行入场前检测与旧文字的重叠，把挡住的旧元素快速清掉 |
| `entryLead()` | 计算入场动画的提前量，让文字在真正唱到那一刻恰好落位 |
| `showBreak()` | 开头/结尾没有歌词的时间段显示“歌名 + 艺人”的居中画面 |
| `addAdlib()` | 把括号里的和声/补充词做成侧边小字 |

## 4. Motion Graphics 整行动效

| 函数 / 常量 | 作用 |
| --- | --- |
| `MG_SHOTS` | 整行动效模板集合，例如 `bars`（条块揭示）、`slam`、`hero`（超大字）、`frame`（画框）、`steps`、`editorial`、`headline`、`split`（分屏）、`band`、`typeon` 等 |
| `MGLAY` | 把构图名映射到 MG 类型；`layoutFor()` 选中带 MG 标记的布局时走 `mgShow()` 而不是普通逐词 `build()` |
| `mgShow()` | 为一行歌词创建 MG 镜头：文字块、装饰条、侧边注释、分镜、遮罩等 |
| `mgTick()` | 每帧根据歌曲时间 `p` 推进 MG 元素的位移、缩放、裁剪、填充条、光标、漂移和镜头推进 |
| `mgRetire()` / `mgClear()` / `mgKineticOut()` | 切换行或异常重置时清理 MG 画布 |
| `MG` 状态对象 | 保存 MG 计数器、方向、上一次版式、背景/面板状态和过渡状态 |

## 5. 镜头代码（Camera）

镜头代码位于页面“camera: tiktok-edit style moves”注释开始的整段，专门负责“文字怎么在画面里移动/缩放/倾斜”。

### 5.1 镜头开关与幅度

| 函数 / 变量 | 作用 |
| --- | --- |
| `S.camMode` | 镜头模式设置：`off` 关闭、`tiktok` 动感、`subtle` 轻微、`auto` 自动等 |
| `camOn()` | 判断当前是否允许镜头运动：模式不为 `off`、未开启低性能 `S.low`、主画面可见 |
| `camK()` | 镜头幅度系数：`subtle` 乘 0.45，并随 `S.react`（动效强度）缩放 |
| `CAM` | 镜头运行状态：当前 pulse 动画、最近 punch/word nudge 时间、drop 标记 |
| `camCams()` | 取当前歌词各屏幕对应的 `.cam` 镜头元素 |
| `camAnim()` / `camCur()` | 用 Web Animations API 播放镜头动画，并在新动画前提交/取消旧动画，避免多个动画叠加冲突 |

### 5.2 自动选择镜头语言

- `camEff()`：`auto` 模式下按歌曲段落决定用 **Follow**（跟随）还是 **Stream**（流式）。
  - 主歌段落只有约 40% 概率用 Stream，副歌/桥段/前副歌固定 Follow；
  - 没有段落信息时用歌名+艺人的哈希固定为整首歌选一种风格，快歌更偏向 Follow。
- `camPick()`：决定某一行是否启用镜头运动；按段落基础概率（主歌 0.25、前副歌 0.4、副歌 0.6、桥段 0.3）再乘 `S.camAmt`（镜头幅度设置）；普通段落不会连续两行都用，副歌例外。

### 5.3 歌词入场镜头 `camEnter()`

- 根据当前行文本和重复次数哈希，从 `whip`（横向甩入）、`whipV`（纵向甩入）、`spin`（旋转）、`swing`（3D 摆动）、`punch`（推近）、`rise`（上移）、`dutch`（轻微斜角定格）中选一个入场动作。
- 副歌第一行强制使用 `punch` 推近；很短的快速行只用快速的 `whip` / `whipV` / `rise`。
- `punch` 会把镜头缩放中心放在本行最大的词上，形成朝关键词推近的效果；缩放倍率有上限（约 1.3 倍）。
- 镜头动画和文字自身入场动画分层播放，互不覆盖。

### 5.4 Follow 跟随镜头

- `camFollowTo()`：把镜头平滑滑到目标词，使该词居中；遇到长音（`hold > 1.1s`）会继续缓慢漂移而不是停住。缓动曲线 `EASE = cubic-bezier(.65,0,.35,1)`。
- `camFollowStart()`：每行开始时让镜头从上一行方向“旅行”到新行第一个词；根据镜头分镜 `crane`（升降机）、`dolly`（沿行平移）做不同起始位。
- `camFollowWord()`：在逐词高亮触发时调用，把镜头滑向当前正在唱的这个词；最后一个词唱完后设置 `revealAt`。
- `camReveal()`：一行唱完后把镜头拉回并缩小到 `1/z`，在一屏内展示整行歌词。
- `camTravelOut()`：旧行退场时，镜头朝一个方向甩出并淡出，接着从反方向接入下一行，形成连续的转场。
- `camWord()`：在 Follow 模式下对当前词做一个很小的“看向它”轻推（位移 + 轻微缩放），每 140ms 限一次。
- `camPunch()`：鼓点触发的快速缩放脉冲（Follow 约 3.5%，Stream 额外加轻微旋转）；约 210ms 冷却。
- `camShake()`：重拍 drop 触发的衰减式抖动 + 缩放 + 轻微旋转；Follow 模式会去掉位移和旋转只保留缩放，避免画面太乱。

### 5.5 Stream 流式镜头

- `streamOn()`：判断当前是否启用 Stream（`auto` 选择 stream 或明确模式且镜头开启）。
- `ST`：Stream 状态：`live` 里保存已经唱过的行，`lastIdx` 记录上一行编号。
- `streamKeep()` / `streamClear()`：保留旧行并让它们继续留在画面上，或整组清理。
- `pathAim()` / `pathCamTo()`：根据版式阶段（right/down/diag/wave/…）和当前词计算镜头目标；通过平移 `.exit` 把所有已存在的行一起移动，让它们像在同一张长画布上滚动。相距太远的行设置 `display:none`，避免生成超大纹理。
- `pathArrange()` / `pathWord()`：每行开始时把新行排到下方，之后每个词触发镜头继续下移；旧的歌词行逐级变淡（0.6 / 0.38 / 0.22）。
- `streamArrange()`：把每一行按垂直间距叠起来，镜头下移时旧行整体上滑，超出屏幕的旧行淡出移除，最多保留约 5 行。

### 5.6 Canvas 画布镜头与字母穿越

- `CV` / `canvasKeep()` / `canvasArrange()`：另一个“歌词留在原地、镜头去旅行”的画布模式。旧行被缩小（0.62 / 0.45）、按年龄变淡、并被推离新行避免重叠；最多保留若干行（由哈希决定 2~5 行）。
- `DIVE_CH` / `counterOf()` / `diveTry()` / `diveRun()`：字母穿越镜头。用 Canvas 绘制候选字母（O、A、R、e、0、8 等），从外部洪水填充找字母内部的封闭空洞；满足圆形度和面积要求后，让整行文字朝镜头飞速放大，镜头穿过这个字母的洞接入下一行。只在段落切换进入副歌/桥段、或长呼吸后的特定行触发，并避免短时间连续触发。
- `S.camTravel` / `S.dive`：临时保存镜头旅行方向和字母穿越参数。

> 设置里的“镜头运动/镜头幅度”会通过 `camOn()`、`camK()` 和 `camPick()` 影响上面所有镜头行为；`S.low` 开启时全部镜头自动关闭。

## 6. 音频分析与律动特效

| 函数 / 对象 | 作用 |
| --- | --- |
| `AU` | 音频分析状态：`low`/`mid`/`high`/`tot`、`kick`/`hat`/`drop` 事件、`flat`/`dist`、`vocal`、`secE`、AGC 峰值等 |
| `onAudio(a)` | 接收 128 段频谱（0~1），做清理与自动增益归一化，计算频段能量和节拍事件，更新 `S.beat`、`AU.*` 并触发歌词特效 |
| `runFx()` / `aimLight()` | 每帧运行音频灯光：跟随当前词移动 `#light`、低频呼吸、鼓点脉动、drop 爆发、副歌/失真段增益、背景层随低频提亮 |
| `linePulse()` | 鼓点/重拍时让整行歌词做一次短促缩放脉冲 |
| `wordFxKind()` / `stretchWord()` / `wordFx()` | 根据单词含义触发专属文字动画：fall/rise/spin/shake/boom/small/big/fade/stretch/pulse/glow/bounce/swing/float/tilt/blur/flip/glitch/slide/drip/color/wobble/zoom/echo 等；长音词会拉伸，高能量词会放大 |
| `impactFlash()` | 在关键词位置生成一次光晕爆闪并给屏幕上的文字一个回弹 |
| `DG.audio()` | 调试模式下把音频帧传给诊断面板 |

### 三条音频输入路径

1. **Wallpaper Engine 原生**：`wallpaperRegisterAudioListener(onAudio)` 提供 128 段频谱，这是 WE 模式下的主要输入。
2. **Edge / 浏览器 + Rust 助手**：`helperAudioInit()` 建立 `EventSource('http://127.0.0.1:39765/audio-stream')`，解析 `data: 1,v1,...,v128` 帧并调用 `onAudio()`；本地歌曲文件正在播放时跳过远程帧，避免两路频谱互相覆盖。
3. **浏览器本地歌曲**：`LOCAL` 模块使用 `AudioContext` + `AnalyserNode` 计算频谱，`pump()` 每帧调用 `onAudio()`。

## 7. 歌词解析、搜索与同步

| 函数 | 作用 |
| --- | --- |
| `parseLRC()` | 解析标准 LRC 和增强 LRC（`<mm:ss.xx>` 逐词时间），过滤制作人员信息，解码 HTML 实体 |
| `dropTranslations()` | 去掉与主歌词同时间的翻译/罗马音行，避免重叠 |
| `prepLines()` | 合并相邻重复短行、分离括号 ad-lib、拆开过长中文/英文行、标记副歌重复次数；删除两句歌词之间的空行，让长间奏时上一句歌词一直保留到下一句到来（不再插入歌名过场） |
| `markSections()` | 按停顿划分主歌/副歌/前副歌/桥段，把 `sec` 信息写入每行歌词 |
| `getJSON()` / `getJSONOnce()` | 统一网络请求；`file://` 页面优先走助手 `/proxy` 代理，失败再直连，其他环境优先直连 |
| `fetchLyrics()` | 多源歌词搜索与评分：LRCLIB、网易云音乐、酷狗、Musixmatch 等；保留逐词时间版本 |
| `fetchMood()` | 结合歌曲标签、可选 Last.fm 标签和音频能量估算情绪 |
| `SY` / `calcSync()` / `easeSync()` | 用歌词行起点与音频人声起音做匹配，自动计算同步偏移；支持 ±0.1s 手动微调 |
| `pos()` / `rawPos()` / `stallCheck()` | 维护播放时钟；检测播放器停止上报/静音卡顿并保持或恢复进度 |
| `heal()` / `softReset()` / `refreshAll()` | 每秒自检歌词、音频、情绪、时钟是否正常，自动重订阅、重试搜索或刷新 |
| `toggleHide()` | 临时隐藏当前歌曲歌词 |

## 8. 情绪、调色与编舞

- `updateMoodNow()`：把标签情绪和实时音频能量平滑成当前演出强度；影响调色、字体风格、镜头和灯光。
- `songHue()` / `gradFromPal()`：从歌名/艺人生成主题色与渐变背景。
- `sectionChange()` / `S.choreo`：按主歌/副歌/桥段切换字体、版式和镜头策略。
- `S.moodOn` / `moodon`：设置里可关闭情绪驱动。

## 9. 背景与自定义背景

| 函数 / 设置 | 作用 |
| --- | --- |
| `setBgMode()` | 切换背景模式：专辑封面、纯色、渐变、流动渐变、动态色块、关闭（关闭时使用自定义背景） |
| `applyBg()` / `blobs()` | 根据情绪调色板生成背景渐变/流动色块 |
| `uimgTick()` / `applyBgOwn()` | 加载/显示自定义背景图片或视频，并按播放状态与压暗设置调整透明度 |
| `bgimagedim` | 自定义背景的基础压暗，始终生效 |
| `bgplaydim` | 播放时在基础压暗上再额外压暗一层，暂停/无歌曲恢复 |
| `bgplay` | 歌曲播放期间是否继续显示自定义背景图片/视频 |
| `/pick?kind=image\|video` | 通过助手调用 Windows 原生文件对话框选择本地背景文件；无法直接输入任意路径时用这个按钮选择 |

## 10. 封面、歌曲信息与显示角色

| 函数 / 元素 | 作用 |
| --- | --- |
| `coverSet()` / `coverClear()` / `applyMediaThumb()` | 统一的封面貌状态机：同一 URL 不重复设置；图片加载成功才加 `.has` 显示 `<img>`；失败/坏图立即移除显示并清空 `src`，去掉裂图图标 |
| `.covPh` / `#noteIco` | 无封面时显示的内联 SVG 音符图标占位，带柔光、描边、投影和轻微浮动；有封面后立即切换，不做缓慢透明度过渡 |
| `updInfo()` / `updBar()` | 更新左下角歌名/艺人/进度条/播放状态和封面 |
| `#ribbon` / `setEcho()` | 右侧歌词条和回声大封面显示角色，可在设置中开关 |
| `#sync` | 同步工具按钮行：`« earlier`、偏移值、`later »`、`↺`、`⟳`、`✕`、`设置`、`🎵 选择歌曲`（本地歌曲开启时才显示） |

## 11. 设置小窗

- `#settingsWin`：固定面板，由右下角 `#gear` 按钮打开/关闭，支持拖拽标题栏、滚动、重置默认值和本地持久化。
- `PROPS` / `DEFAULTS`：所有设置项的声明（滑块、开关、下拉框、文本、背景文件选择等）。设置覆盖：整体压暗、背景模式、自定义背景、播放时显示背景、背景压暗、歌词布局/字体、动效强度、镜头模式/幅度、情绪开关、显示角色、Last.fm API Key、本地歌曲检测、音频来源偏好等。
- `saveProps()` / `applyProps()`：把设置写入 `localStorage` 并即时应用到页面。
- `localSongHook()`：切换本地歌曲检测开关，控制 `#pickSong` 按钮显隐。

## 12. 浏览器本地歌曲 `LOCAL`

- 默认关闭；在设置打开“启用本地歌曲检测（Edge / 浏览器）”后显示“选择歌曲”按钮。
- 支持 `<input type=file>` 选歌和拖放音频文件。
- `parseTags()`：解析 ID3v1/ID3v2 的标题、艺人、专辑、封面，以及部分音频容器标签。
- `AudioContext` + `createMediaElementSource` + `AnalyserNode(fftSize=256)`：播放时由 `pump()` 每帧把频谱传给 `onAudio()`。
- `#localBar`：底部本地播放控制条（播放/暂停、上一首、下一首、进度、关闭）。

## 13. 音频来源识别（浏览器与本地音乐）

- `SRC` / `srcPoll()`：每 650 ms 请求本地助手 `/state`，获取当前媒体会话（应用、标题、艺人、专辑、状态、进度、封面）。
- `srcApplySession()` / `applyMediaPlayback()` / `applyMediaTimeline()`：把选中的应用会话应用到壁纸网页，包括歌曲信息、封面、时间轴和播放状态。
- 应用优先级：本地音乐应用优先，浏览器音频作为回退；设置里的“音频来源”可手动指定应用，避免 Edge 与 AM-Light/网易云等同时存在时来回切换。
- `SRC.ver` / `SRC.proxy`：检测助手升级或代理可用后自动重搜歌词。
- `SRC_URL = http://127.0.0.1:39765`：本地助手固定地址。

## 14. 空闲时钟、自愈与 Wallpaper Engine 兼容

- `clockWords()` / `showClock()`：无歌曲、暂停或播放但无歌词（按 `noLyrMode` 设置）时显示时钟。
- `pauseMode === 'dim'`：暂停时保留歌词画面并压暗。
- `heal()`：每秒自检并修复音频监听、歌词重试、时间轴和情绪。
- `visibilitychange` / resize：页面隐藏时暂停动画，窗口大小变化时重新计算屏幕区域。
- `wallpaperRegisterAudioListener` / Wallpaper Engine 媒体属性回调：存在时走 WE 原生接口；不存在时走助手 `/state` + `/audio-stream` 的浏览器路线。
- `project.json` 的 `supportsaudioprocessing: true` 让 Wallpaper Engine 向网页提供音频频谱。

---

# 二、Rust 音频助手功能列表

源码：`audio-source-helper-rs/src/main.rs`，监听 `127.0.0.1:39765` 的单实例 Windows 本地 HTTP 助手：

- **媒体会话发现**：通过 Windows SMTC 轮询当前媒体会话，返回应用名、标题、艺人、专辑、播放状态、进度和封面。
- **`/state`**：JSON 输出当前所有会话及选中状态。
- **`/thumb`**：按应用和版本号返回缓存的专辑封面，找不到时回退当前封面或 404。
- **`/proxy`**：WinHTTP 直连与系统代理并行请求，仅允许 LRCLIB、网易云音乐、酷狗等白名单域名，解决 `file://` 页面歌词接口跨域。
- **`/audio-stream`**：WASAPI loopback 采集默认输出设备声音，Hann 窗 2048 点 FFT 后聚合为 64 段（复制为 128 段），通过分块 SSE（`data: 1,...` / `data: 0`）约每 30 ms 推给网页。
- **`/pick`**：调用 `GetOpenFileNameW` 弹 Windows 原生文件选择框，供网页选择背景图片/视频。
- **`/ping` / `/version`**：版本探测与能力标记（`proxy`、`audio`）。
- **单实例与旧版替换**：端口被占用时检查旧助手版本，自动结束旧进程并接管端口。
- **低占用编译**：Release 使用 `opt-level="z"`、LTO、`panic="abort"`、`strip`，常驻内存约 30 MB 工作集 / 8 MB 私有内存。

### 编译

需要 Windows + Rust（MSVC 工具链）：

```powershell
cd audio-source-helper-rs
$env:CARGO_HTTP_MULTIPLEXING='false'
cargo build --release
```

生成 `audio-source-helper-rs\target\release\audio-source-helper.exe`，复制到 `index.html` 同目录后双击运行。仓库不包含编译后的 exe 和 `target/`。

### 停止助手

双击 `停止音频助手.bat`，或直接结束 `audio-source-helper.exe` 进程。

---

# 三、使用方式

## Wallpaper Engine

1. 把 `index.html` 和 `project.json` 放进 Wallpaper Engine 的 web 壁纸项目目录，或通过“创建壁纸 → 网页”指定 `index.html`。
2. 确认 `project.json` 的 `supportsaudioprocessing` 为 `true`（音频频谱由 Wallpaper Engine 直接提供，不需要助手）。
3. 应用后即可看到歌词动画和音频律动；文字排版、背景、镜头、音效等属性在壁纸页面的设置小窗里调整。

## Edge / Chromium 独立打开

1. 先启动 `audio-source-helper.exe`。
2. 用 Edge 打开 `index.html`（支持 `file://`）。
3. 网页会自动连接 `http://127.0.0.1:39765` 获取媒体会话、封面、歌词代理和音频频谱；不启动助手也可以作为静态歌词页本地播放歌曲（在设置里开启本地歌曲检测）。
4. 修改设置后点击右下角“设置”按钮重新打开设置小窗。

---

# 备注

- 歌词检索、封面和媒体信息依赖第三方公开接口与 Windows 媒体会话，接口变动或版权限制可能导致个别歌曲无歌词/无封面。
- “Last.fm API Key”是可选设置，不填也能根据音频能量和歌曲元数据估算情绪。
- 自定义背景图片/视频路径保存在浏览器本地存储中，换电脑或移动文件后需要重新选择。
- 项目仅供个人学习与桌面美化使用；歌词、封面等版权归原权利人所有。
