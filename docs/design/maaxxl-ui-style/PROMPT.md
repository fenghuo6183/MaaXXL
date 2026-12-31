# MaaXXL「松岚 Pine Mist」完整实现提示词

> 用法：把下面**「主提示词」**整段（从“你是一名…”到“汇报格式”）复制给编码 Agent，即可独立完成 MaaXXL 界面的视觉改版。设计规范全文见 [README.md](README.md)，机器可读 token 见 [tokens.json](tokens.json)，高保真视觉稿见 `preview/`。文末另附一段**短版风格提示词**，适合设计/生图模型或快速对话。

---

## 主提示词

### 0. 一句话任务

把 MaaXXL（Rust + Win32/GDI+ 的 Windows 桌面工具）的界面改版为「松岚 Pine Mist」视觉风格：瓷雾底、松墨绿唯一实心主操作、左侧状态轨、日志刻度栏；**只改视觉层与必要的排版细节，不改业务逻辑、控件 ID、文案语义**，并修复 9 个现状界面问题。

### 1. 你的角色

你是一名既懂桌面 UI 设计又懂 Win32/GDI+ 实现的工程师。你对每个像素、间距、字重、颜色和状态都有要求；你会先读代码与截图、写清 token 与组件映射，再动手；你边做边用实机截图批判自己，交付前逐项核验，不把“应该没问题”写成“已验证”。

### 2. 开始前必须核对的现场（先只读，后动手）

1. **仓库与工作树**：主仓库 `D:\code\XXL MAA`，交付代码在 `local/maa-studio`（`main` 工作树，当前已有他人未提交改动：`assets/sortie/lobby_avatar.png` 删除、`src/sortie.rs`、`src/story.rs` 修改、`assets/sortie/lobby_sortie.png` 未跟踪）。**不要碰这些改动，不要切走/重置共享 HEAD，不要动其他 worktree。** 按仓库规则新建会话分支或独立 worktree（例如 `session/<YYYY-MM-DD-HHMM>-ui-pine-mist`）；提交前对 diff 做敏感信息扫描；提交信息遵循 `<type>(<scope>)?: <subject>`；不 force push、不改历史；推送与合并遵循仓库既定规则，发布/部署另行授权。
2. **目标文件**：`local/maa-studio/src/ui.rs`（main 上约 3732 行，GDI+ flat API：`GdipAddPathArc`、`GdipCreatePath`、`GdipCreateSolidFill`、`GdipDrawString` 等；`App { fonts, scale, tab, focus_task, sortie_mode, devices, log_lines, ... }`；Per-Monitor V2 经 `set_ui_scale`；`sp()` 做逻辑坐标缩放；大量标签/按钮/复选/列表项是 owner-draw 子窗口 + GDI+ 绘制）。**行号以你实际读到的为准**，下表为 main 044eee3 的参照：

| 位置 | 参照行号 | 说明 |
| --- | --- | --- |
| 颜色常量 | 171–190 | `BG`、`CARD`、`INK`、`INK_2`、`MUTED`、`FAINT`、`ACCENT`、`ACCENT_DARK`、`ACCENT_DEEP`、`ACCENT_SOFT`、`ACCENT_SOFT2`、`ACCENT_LINE`、`BORDER`、`FIELD_BORDER`、`LOG_BG`、`PILL_BG`、`DISABLED_TEXT`、`WARN`、`WARN_DOT`、`WARN_SOFT` |
| 窗口尺寸 | 979–1010 | 默认逻辑 1200×800，随系统 DPI 缩放并受屏幕限制 |
| `layout()` | 1546 | 逻辑宽高下限钳到 max(w,1040)/max(h,640) |
| `place_topbar()` | 1575 | HEADER(70,10,100,32)、TAB_DAILY(24,56,76,44)、TAB_SETTINGS(108,56,76,44) |
| `layout_daily()` | 1605 | 左/中/右三栏；`TASKS_TITLE`、任务行（`g.row_h`、`g.row_step`）、`PANEL_TITLE`、`PANEL_DESC`（**现仅 44 px 高，长描述被裁**） |
| `layout_settings()` | 1842 | 连接设置 + 使用说明 + 日志 |
| `paint_surface()` | 1971 | 画布/背景 |
| `paint_log_card()` | 2067 | 日志卡片 |
| `paint_daily_cards()` | 2121 | 日常页卡片 |
| `paint_settings_cards()` | 2280 | 设置页卡片 |
| `draw_own_item()` / `draw_tab_item()` / `draw_button_item()` / `draw_check_item()` / `draw_market_option()` / `draw_list_item()` | 2329 / 2356 / 2406 / 2492 / 2604 / 2657 | owner-draw 各控件 |
| `draw_text()` | 3743 | 文字绘制 |

3. **控件 ID 一律不得改动**（测试与 Win32 消息依赖）：`TIMER=1`、`HEADER=112`、`TAB_DAILY=129`、`TAB_SETTINGS=131`、`TASKS_TITLE=143`、`PANEL_TITLE=145`、`PANEL_DESC=146`、`CHECK_LOGIN=132`、`CHECK_GUILD=133`、`CHECK_PET=134`、`CHECK_SORTIE=135`、`CHECK_WORK=136`、`CHECK_SUMMON=137`、`CHECK_QUEST=138`、`CHECK_MARKET=139`、`ALL=140`、`NONE=141`、`DONE_LABEL=142`、`DEVICES=108`、`DEV_LABEL=147`、`DEV_EMPTY=153`、`PATH=100`、`PATH_LABEL=114`、`BROWSE=111`、`PORT=101`、`PORT_LABEL=115`、`CONNECT=102`、`REFRESH=103`、`DIAGNOSE=104`、`ACCOUNT=154`、`PASSWORD=155`、`SAVE=156`、`ACCOUNT_LABEL=157`、`PASSWORD_LABEL=158`、`OPT_SILVER_20=116`、`OPT_SILVER_50=117`、`OPT_GOLD_20=118`、`OPT_GOLD_50=119`、`OPT_COIN_SILVER=120`、`OPT_COIN_GOLD=121`、`SORTIE_MODE_STORY=160`、`SORTIE_MODE_SIDE=161`、`SORTIE_MODE_ACTIVITY=162`、`SORTIE_MODE_CHALLENGE=163`、`SORTIE_ACTION=164`、`SORTIE_DIFF_NORMAL=165`、`SORTIE_DIFF_HARD=166`、`SORTIE_TARGET_CAPTION=167`、`SORTIE_CHAPTER=168`、`SORTIE_STAGE=169`、`REPORT_TITLE=127`、`LOGIN=128`、`DETAIL_BODY=152`、`SETTINGS_TITLE=148`、`SETTINGS_HELP_TITLE=150`、`SETTINGS_HELP=151`、`LOG=109`、`CLEAR=106`、`CONTROL_LIMIT=180`、`LOG_LIMIT=240`、`BS_OWNERDRAW_RAW=0x000B`、`ODT_LISTBOX_RAW=2`。
4. **设计与验证资产**（同仓库 `docs/design/maaxxl-ui-style/`，在独立 worktree/分支查看即可）：`README.md` 规范、`tokens.json`、`preview/daily.html` / `settings.html` / `styleboard.html` / 同名 `.png`。现状实机截图在 `local/maa-studio/local/preview-check/rust-native/`（`ui-daily-ready.png`、`ui-settings.png`、`ui-wide.png`、`ui-market-all-options.png`、`ui-min.png`、`ui-login-popup.png`）。
5. **截图与验证工具**：`local/maa-studio/tests/windows_preview.py` 用 Win32 自动化 + ImageGrab 截图；按仓库现有方式构建（如 `cargo build --release`），具体命令先查 README / 脚本，不臆造。
6. **硬依赖约束**：只使用现有 Rust 依赖与 GDI+ / Win32 API；**不新增 crate、不改 `Cargo.toml`、不引入图片/字体/图标资源文件**（图标用 GDI+ 路径绘制或用已有矢量/几何绘制，不加载外部 PNG/SVG）；不改业务逻辑与运行流程。

### 3. 设计方向：松岚 Pine Mist

> 瓷雾底、松墨绿与一条安静的仪表刻度：冷静、可信、精确的桌面操作台。

- **印象**：这不是游戏皮肤、不是营销页、也不是数据大屏；它是每天打开一次、用来确认“连接正常、任务勾对、点一次运行”的仪表。打开时应当安静、干净、信任感强；唯一高饱和的松墨绿出现在底部「运行任务」上。
- **六条原则**：
  1. **一个实心锚点**：全屏只有底部「运行任务」是实心松墨按钮；全屏只有品牌标记（30 px 方块）与运行中的停止按钮（陶红实心）例外。其余动作为 tonal（松雾底）、secondary（白底描边）、ghost（透明文字）。
  2. **状态 = 结构 + 文字 + 颜色**：状态签、行内文字（已接入 / 待开发 / device / unauthorized）、左侧状态轨共同表达状态；颜色只是第三重。
  3. **无阴影、无渐变**：层次只靠瓷雾画布 → 纸白面板（16 px 圆角、1 px `#E0E7E2` 描边）→ 内嵌面（日志框、设备列表、完成后块）。
  4. **排版即品牌**：品牌锁定（松墨方块勾 + MaaXXL 词标 + 竖线 + “XXL 日常助手”）、固定字阶、时间与数字等宽对齐。
  5. **细节编码真实信息**：左侧 3 px 状态轨只标当前查看的任务；日志 62 px 时间栏只放时间；设置页 1.–6. 是真实步骤；装饰性编号、眉题、分隔线一律不加。
  6. **克制的语义色**：松墨 = 成功 / 就绪 / 已接入 / 选中；琥珀 = 警告 / 待授权 / 未开始；陶红 = 错误 / 失败 / 停止。不用 emoji、彩色图标、双色图标、图标字体。
- **反模式（禁止出现）**：SaaS 同质阴影圆角卡片；全大写/字距拉宽的眉题；没有真实顺序的 01/02/03 编号；标题里只给一个词加斜体/加粗/变色；用中点 `·` 拼接中文标题；按钮文字加箭头；渐变/紫霓虹/发光/玻璃拟态；emoji 任务图标；五颜六色日志；每个按钮都实心；用颜色单独表达状态；装饰性动效；展示未实现的功能、快捷键或假状态。
- **唯一记忆点**：底部偏右的实心松墨「运行任务」。其余一切安静守纪。

### 4. 设计 token（完整值见 `tokens.json`）

**颜色**（GDI+ 用 RGB 十进制；对比度为 WCAG 2.x 计算值）：

| token | hex | RGB | 用途 | 白底对比 |
| --- | --- | --- | --- | --- |
| mist | `#F2F5F2` | 242,245,242 | 画布 | — |
| paper | `#FFFFFF` | 255,255,255 | 面板/输入/次按钮 | — |
| pine | `#0E6B4C` | 14,107,76 | 主按钮、选中、已接入、成功行 | 6.51 |
| pine-deep | `#0B5B40` | 11,91,64 | 主按钮悬停 | — |
| pine-pressed | `#094A34` | 9,74,52 | 主按钮按下 | — |
| pine-tint | `#E8F3EE` | 232,243,238 | tonal 按钮底 | `pine` 在其上 5.73 |
| pine-tint-soft | `#F1F8F5` | 241,248,245 | 淡底/幽灵悬停 | — |
| pine-line | `#C7E0D4` | 199,224,212 | 选中行描边 | — |
| pine-line-soft | `#D2E7DC` | 210,231,220 | 完成后块描边 | — |
| pine-row | `#EAF4EF` | 234,244,239 | 选中行底、完成后块底 | `pine` 在其上 5.79 |
| ink | `#131C17` | 19,28,23 | 标题、主文字 | 17.41 |
| ink-strong | `#17201B` | 23,32,27 | 任务名 | 16.68 |
| ink-body | `#3B4A43` | 59,74,67 | 正文、日志正文 | 9.35 |
| ink-secondary | `#4C5A53` | 76,90,83 | 次级正文 | 7.25 |
| graphite | `#46554D` | 70,85,77 | 表单标签 | — |
| secondary | `#5E6D65` | 94,109,101 | 说明、元信息、占位、未激活标签 | 5.45（瓷雾底 4.96） |
| mist-gray | `#637269` | 99,114,105 | 时间、提示、连接 IP | 5.07（日志底 4.83） |
| icon | `#5E6E66` | 94,110,102 | 默认线性图标 | 非文本 |
| icon-off | `#B4BFB9` | 180,191,185 | 禁用图标 | 非文本 |
| border | `#E0E7E2` | 224,231,226 | 面板描边 | — |
| field-border | `#D7DFD9` | 215,223,217 | 控件描边 | — |
| field-border-hover | `#C6D2CA` | 198,210,202 | 控件悬停描边 | — |
| hairline | `#EEF2EF` | 238,242,239 | 发丝线 | — |
| brand-rule | `#D9E1DC` | 217,225,220 | 品牌竖线 | — |
| surface-inset | `#F7F9F8` | 247,249,248 | 设备列表容器底 | — |
| surface-log | `#F8FAF8` | 248,250,248 | 日志框底 | — |
| surface-foot | `#FBFCFB` | 251,252,251 | 底栏底 | — |
| log-divider | `#E4EAE6` | 228,234,230 | 日志竖线 | — |
| log-border | `#E8EEEA` | 232,238,234 | 日志框描边 | — |
| pill | `#EEF2EF` | 238,242,239 | 中性签底 | — |
| neutral-ink | `#56645C` | 86,100,92 | 中性签文字 | 中性底 5.51 |
| check-border | `#BCC7C0` | 188,199,192 | 未选复选框描边 | — |
| focus-ring | `#DDEFE6` | 221,239,230 | 聚焦 3 px 外环 | — |
| ok-dot | `#12A06B` | 18,160,107 | 正常/就绪点 | 非文本 |
| ok-soft | `#E7F2EC` | 231,242,236 | 成功签底 | `pine` 在其上 5.68 |
| warn | `#8A5300` | 138,83,0 | 警告文字、警告日志 | 警告底 5.60 |
| warn-bg | `#FBF0D9` | 251,240,217 | 警告签底 | — |
| warn-dot | `#D08A16` | 208,138,22 | 警告点 | 非文本 |
| warn-line | `#EBD7AE` | 235,215,174 | 警告签描边 | — |
| danger | `#A33A27` | 163,58,39 | 错误文字、错误日志 | 错误底 5.57 |
| danger-bg | `#FBE8E4` | 251,232,228 | 失败签底 | — |
| danger-solid | `#B8422C` | 184,66,44 | 停止按钮（实心） | 白字 5.45 |
| danger-solid-hover | `#A33724` | 163,55,36 | 停止按钮悬停 | 白字 6.71 |
| disabled-bg | `#E7EFEA` | 231,239,234 | 禁用按钮底 | — |
| disabled-text | `#9FB2A8` | 159,178,168 | 禁用文字（不得用于可用控件） | 豁免 |
| scrollbar | `#CBD7CF` | 203,215,207 | 面板滚动条 6 px | 非文本 |
| scrollbar-log | `#D3DDD7` | 211,221,215 | 日志滚动条 5 px | 非文本 |
| hover-surface | `#F5F8F5` | 245,248,245 | 任务行悬停底 | — |
| field-disabled-bg | `#F6F8F6` | 246,248,246 | 禁用复选框底/按钮悬停 | — |

**旧常量映射**（`ui.rs` 171–190）：`BG`→`#F2F5F2`；`CARD`→`#FFFFFF`；`INK`→`#131C17`；`INK_2`→`#4C5A53`；`MUTED`→`#5E6D65`；`FAINT`→`#637269`；`ACCENT`→`#0E6B4C`；`ACCENT_DARK`→`#0B5B40`；`ACCENT_DEEP`→`#094A34`；`ACCENT_SOFT`→`#E8F3EE`；`ACCENT_SOFT2`→`#F1F8F5`；`ACCENT_LINE`→`#C7E0D4`；`BORDER`→`#E0E7E2`；`FIELD_BORDER`→`#D7DFD9`；`LOG_BG`→`#F8FAF8`；`PILL_BG`→`#EEF2EF`；`DISABLED_TEXT`→`#9FB2A8`；`WARN`→`#8A5300`；`WARN_DOT`→`#D08A16`；`WARN_SOFT`→`#FBF0D9`。

**字体**：西文与数字 `Segoe UI Variable Text`（回退 `Segoe UI`）；中文 `Microsoft YaHei UI`（回退 `Microsoft YaHei`）；词标 `Segoe UI Variable Display` 19 px / 600 / -1% 字距；日志时间 `Cascadia Mono` 10.5 px（回退 `Consolas`）；时间、端口、计数使用等宽数字（tnum）。字体先检测可用性再创建，缺失时按回退链选择，不加载外部字体文件。

**字阶**（字号 / 行高 / 字重 / 颜色）：词标 19/26/600/ink；面板标题 15/22/600/ink；任务名 14/20/500/ink-strong；顶部标签 14/20/500（激活 600）/secondary→ink；正文 13/22/400/ink-body；控件 13/18/500；表单标签 12.5/18/500/graphite；元信息辅助 12/18/400/secondary 或 mist-gray；任务状态文字 11.5/16/500(pine) 或 400(secondary)；状态签 11.5/16/500（设备行内 11）；日志正文 12.5/20/400/ink-body（错误 danger、警告 warn、成功 pine）；日志时间 10.5/20/400/mist-gray；品牌副描述 11.5/16/400/secondary。

**空间**：4 px 栅格；默认逻辑 1200×800，最小逻辑 1040×640；顶栏高 60、底栏高 64、主体 padding `10 16 16`、栏距 16、面板内边距 20（面板头 `16 20 12`、体 `2 20 16`、日志框外边距 `0 16 16`）；控件高 36；主按钮高 42（`padding: 0 24 0 19`，字号 14/600，图标间距 8）；小按钮 28–32；任务行高 50 间隔 6；设备行 42；复选框 18；图标 18。
**圆角**：面板 16；内嵌面 12；任务行/主按钮 10；输入/按钮 9；小按钮 7；复选框/状态签 6；设备状态签 5；左轨/滚动条 2–3。
**图标**（20×20 视口，渲染 18×18，stroke 1.6，round，单色，`README.md` §6 有全部 SVG 路径）：登录=门+进入箭头；公会=盾；培欲=心；出击=准星；打工=公文包；召唤=星芒；任务=清单勾选；市集=购物袋；品牌勾 `M4.5 10.5 8.2 14l7.3-8`（白、2.4）；播放三角 `M2.5 1.4v9.2a.6.6 0 0 0 .92.5l7.2-4.6a.6.6 0 0 0 0-1L3.42.9a.6.6 0 0 0-.92.5z`；完成勾 = 圆底白勾。GDI+ 用 `GraphicsPath` 以折线/贝塞尔近似这些路径。

### 5. 组件规格（必须逐项对齐）

- **按钮**
  - Primary：`pine` 底、白字 14/600、白播放三角；高 42 r10；仅底栏「运行任务」。悬停 `pine-deep`、按下 `pine-pressed`；禁用 `disabled-bg` 底 + `disabled-text` 字与三角（**不保留实心绿**）。运行中变为实心 `danger-solid` + 白色方块图标（「停止任务」），悬停 `#A33724`。
  - Tonal：`pine-tint` 底、无描边、`pine` 字 13/500、高 36 r9（连接端口）；悬停 `#DDEFE6`。
  - Secondary：白底、1 px `field-border`、`#22302A` 字 13/500、高 36 r9（选择、刷新、诊断、保存、全选、清空）；悬停底 `#F6F8F6` 边 `#C6D2CA`。
  - Ghost：透明、`secondary` 字（清空日志，高 28 r7 字号 12）；悬停底 `#F1F5F2`。
  - 小按钮：全选/清空高 32 r9、等宽平分列表底部；清空日志高 28 r7。
  - 焦点：1 px `pine` + 3 px `focus-ring` 或等效可见焦点。
- **输入框**：高 36 r9 纸白底 1 px `field-border`、左右内边距 12、13/500；占位 13/400 `secondary`；悬停边 `field-border-hover`；聚焦边 `pine` + 3 px `focus-ring`；禁用底 `#F7F9F8` 字 `disabled-text`；路径输入 `Cascadia Mono` 12 px + 中段省略保留 `adb.exe`（`PathCompactPathExW` 或自实现中间截断；悬停/聚焦可读全路径）。
- **复选框（自绘，替换系统默认黑框）**：18×18 r6；未选白底 1.5 px `#BCC7C0`；悬停边 `pine`；已选 `pine` 底 + 白勾 1.9 px 圆头（约 11 px 宽）；禁用底 `#F6F8F6` 边 `#DFE6E1`，选中禁用为灰化非松墨。整行仍为点击目标（不改变现有交互）。
- **任务行**（左栏）：高 50 r10、间隔 6、padding `0 10 0 15`；顺序=复选 18 → 图标 18 → 任务名 14/500 → 弹性 → 状态文字 11.5。
  - 默认：透明；图标 `icon`；任务名 `ink-strong`；右“已接入”`pine` 500。
  - 悬停：底 `#F5F8F5`。
  - 选中（当前查看）：底 `pine-row`、1 px `pine-line` 描边、左侧 3×26 `pine` 竖轨（left 4，top/bottom 12，r2）、复选已选、图标 `pine`。
  - 禁用（待开发）：无悬停；复选禁用；图标 `icon-off`；任务名 `secondary` 400；右“待开发”`secondary` 400。
  - 列表底部“全选”“清空”等宽 Secondary 小按钮。
- **设备列表**：容器底 `#F7F9F8` + 1 px `#E7EDE9` r12 p6 行距 4；行高 42 r9 p 左右 10；选中行白底 + 1 px `#BFDCCC`；左 7 px 状态点（`ok-dot`/`warn-dot`/`#B9C4BD`）；主行 12.5/500 `ink` tnum + 副行 11.5/400 `mist-gray`；右侧状态签：`device` 成功、`unauthorized` 警告、`offline` 中性、`失败` 错误。标签行左侧“执行设备”，右侧“客户端类型：官服”。
- **状态签**：高 22 r6 p 0 8、11.5/500；设备行内高 20 r5 p 0 7、11/500；四种配色见 token（成功 `ok-soft`/`pine`；警告 `warn-bg`/`warn`；中性 `pill`/`neutral-ink`；错误 `danger-bg`/`danger`）。不换行。
- **任务设置面板**：面板头左“任务设置：<任务名>”（全角冒号）15/600 + 右状态签；头固定、体纵向可滚（滚动条 6 px `scrollbar`）；说明 13/1.7 `ink-body` 默认最多 2 行，超出显示行内松墨文字按钮“展开 / 收起”（12.5/500）；表单组标签行（12.5/500 `graphite` + 右侧提示 12/400 `mist-gray`）间距 14；连接地址行=输入 + 弹性空白 + 连接端口（tonal）+ 刷新 + 诊断；账号/密码/保存=三列 `1fr 1fr auto`，标签在上，保存与输入底对齐，占位“可留空”；“完成后”块 44 px 高 r10、`#EAF4EF` 底 + `#D2E7DC` 边 + p 左右 12、18 px 松墨圆底白勾 + 13.5/500 `#17402F` 文案。**不得让说明或内容互相覆盖，也不得裁掉底部文字。**
- **运行日志**：面板头左 15/600“运行日志”，右=状态点+“就绪”（12/500）+ Ghost 小按钮“清空日志”；日志框底 `#F8FAF8`、边 `#E8EEEA`、r12；滚动区 padding `10 0 12`；行=时间列 62 px 右对齐右内边距 8、`Cascadia Mono` 10.5/20 `mist-gray` tnum → 1 px `#E4EAE6` 竖线 → 正文列左内边距 10 右 12、12.5/20 `ink-body` 自动换行且悬挂对齐；错误整行正文 `danger`、警告 `warn`、成功 `pine`（时间列不变色）；滚动条 5 px `#D3DDD7`。
- **顶栏**：高 60 左右内边距 20；品牌锁定（30 px 松墨 r9 方块 + 白勾 2.4 → 10 px → 19/600 词标 → 12 px + 1 px `brand-rule` 竖线高 14 → 11.5/400 `secondary` “XXL 日常助手”）→ 24 px → 标签组；标签左右内边距 12、14/500、未激活 `secondary`、激活 `ink` 600、底部 3 px r2 `pine` 指示条（左右内缩 12、距底 9）；右侧连接状态=6 px `ok-dot` + 12/400 `secondary` 文字 + 6 px + IP 12/400 `mist-gray` tnum。
- **底栏**：高 64、底 `#FBFCFB`、顶边 1 px `#E2E8E3`、左右内边距 20；左说明 12.5/400 `secondary`；右主按钮高 42。
- **焦点与滚动条**：禁用系统默认控件外观残留（owner-draw 按钮/复选框/列表项）；滚动条按上述细条样式绘制（若现状为系统滚动条，尽量自绘或隐藏后自绘）。

### 6. 页面布局

- **日常页**：顶栏（品牌锁定、日常/设置、连接状态）；主体三栏：左任务列表 256 → 中任务设置（弹性，1200 宽约 532）→ 右运行日志 348，栏距 16、页边 16；底栏左“完成后：停在 XXL 游戏大厅”+ 右 Primary「运行任务」。左栏头“任务”+ “已选 3 / 8”；8 个任务顺序不变：登录、公会、培欲、出击、打工、召唤、任务、市集（登录/出击/市集已接入可勾；其余待开发禁用）。中栏内容顺序：说明 → 执行设备（3 行设备：`127.0.0.1:16384` 选中、`127.0.0.1:15556`、`127.0.0.1:15555` unauthorized；MuMu-12 · Android 12）→ ADB 路径（输入 + 选择）→ 连接地址（输入 + 连接端口 + 刷新 + 诊断）→ 账号/密码/保存 → 完成后块。其它任务的专有设置（如出击的模式/难度/章节/关卡、市集选项）沿用现有控件与文案，仅统一为同一套按钮/复选/输入/标签视觉。
- **设置页**：顶栏同日常（设置激活）；主体左列两张上下排列的卡（连接设置、使用说明）+ 右列日志 348；连接设置=说明 + ADB 路径行（输入 + 选择 + 刷新）+ 连接地址行（`127.0.0.1:15556` 输入 + 弹性 + 连接端口 + 诊断）+ 提示“端口留空时，自动匹配正在运行的 MuMu 实例。”；使用说明=卡内滚动步骤 1.–6.（序号 11 px 松墨等宽、正文 13/1.72 `ink-body`、步骤间 1 px `hairline`、内边距上下 9）；底栏左“设置连接后回到“日常”页，选择设备后运行任务”、右 Primary 禁用态。
- **窄窗规则**：逻辑宽 ≥ 1120 用 256 / 弹性 / 348；1040 ≤ 宽 < 1120 用 232 / 弹性（≥ 420）/ 320（1040 时 16+232+16+424+16+320+16=1040）；页边与栏距不变。高 640 时中栏、日志框、说明列表纵向滚动，面板头/列表底部按钮/底栏固定。所有尺寸为逻辑 px，经 `sp()` 缩放，不混用物理像素。

### 7. 必须修复的 9 个现状问题（对照 2026-12-31 23:36 实机截图）

1. **说明文字被压住/溢出**：日常页、市集全选项、设置页的说明或底部文字被内容裁切 → 面板头固定 + 体滚动 + 说明 2 行可展开 + 流式布局，不固定 44 px。
2. **ADB 路径硬截断无省略** → 等宽 12 px + 中段省略保留 `adb.exe`，悬停/聚焦可读全路径。
3. **日志行距紧、换行生硬** → 62 px 时间列 + 1 px 竖线 + 12.5/20 + 悬挂对齐。
4. **复选框是系统默认黑框** → 自绘 18×18 r6 三态。
5. **绿色实心与浅绿按钮并存、层次弱** → 只保留底栏唯一实心主按钮，其余 tonal/secondary/ghost。
6. **设置页“使用说明”长文本溢出卡片** → 卡内滚动 + 步骤分隔线 + 行高 1.72。
7. **任务列表“待开发”状态弱** → 纯文字状态 + 禁用三态，保留“待开发”文案。
8. **整体工具感、缺品牌识别** → 品牌锁定 + 瓷雾底 + 松墨主色 + 细线面板 + 4 px 栅格 + 统一线性图标。
9. **文案错误**：使用说明第 4 步写“右上角「运行任务」”，实际按钮在右下角 → 改为“**右下角「运行任务」**”。

### 8. 工作方法（两轮法）与建议步骤

**第一轮：先定系统，再对照清单自审**
- 动手改界面前，先把 §4 的 token 与 §5 的组件映射写成代码常量与注释；对照 §3 反模式清单逐条问：“哪里还像通用 AI 模板？哪里多了装饰？哪里实心绿超量？”先在纸面/注释里修正，再进入实现。

**第二轮：实现并自我批判**
- 每完成一个页面，用实机截图对照视觉稿与旧截图，先批评最弱的视图（通常是设置页、最小窗口或 150% DPI），砍掉一件配饰，再修下一个。

**建议步骤**（每步可编译后再继续）：
1. 只读勘察：确认分支、`ui.rs` 实际行号、字体加载与 `draw_text` 实现、`sp()` 用法、owner-draw 分发、scroll 实现、`windows_preview.py` 用法。
2. 新增/替换颜色、字阶、间距、圆角常量；实现通用绘制助手：圆角矩形（`GdipCreatePath`+`GdipAddPathArc`+`GdipClosePathFigure`+`GdipFillPath`/`GdipDrawPath`）、1 px 像素对齐描边、抗锯齿文字（`SmoothingModeAntiAlias`，`GdipDrawString`+`StringFormat`）、字体可用性检测与回退（Segoe UI Variable → Segoe UI；Cascadia Mono → Consolas）、路径中段省略。
3. 顶栏、底栏、面板表面（画布 `mist`、纸白 r16 细线面板、圆角与间距）。
4. 左栏任务行与自绘复选框（五态）。
5. 中栏：面板头、说明折叠、设备列表、输入/按钮、完成后块；市集选项统一。
6. 右栏日志：62 px 时间列、竖线、换行、行着色、滚动条。
7. 设置页：连接设置卡、使用说明滚动步骤（含第 4 步文案修正）、日志、底栏禁用态。
8. 窄窗 1040×640 的列宽收缩与滚动；检查所有控件不重叠、不裁切。
9. 逐项验收（§11）并生成汇报（§12）。

**GDI+ / Win32 要点**
- 圆角必须用路径绘制（不能只画矩形），描边在缩放后按像素对齐，避免 1 px 线发虚或粗细不一。
- 文字用 `GdipDrawString`，禁用 `DrawText` 造成的旧式生硬观感；换行与省略用 `StringFormat`；中英文混排分别选字体（或按现有 `draw_text` 的混排方案扩展），不让西文字体渲染中文。
- 悬停：`TrackMouseEvent(TME_LEAVE)` + 记录 hot 控件局部重绘；若成本高，hover 可降级为可选，但**选中、禁用、按下、键盘焦点**必须完整。
- 双缓冲避免闪烁（owner-draw 走内存 DC / `WM_ERASEBKGND` 返回 1）；不新增装饰性定时器。
- 保留 `ODS_SELECTED`、`ODS_DISABLED`、`ODS_FOCUS` 的判断与现有控件 ID；不改任何 `WM_COMMAND` 分支的语义。
- 不新增 crate、不改 `Cargo.toml`、不加载外部图标/字体/图片资源；图标用 `GraphicsPath` 折线/曲线绘制。

### 9. 明确禁止（违反任何一条都算不通过）

- 不改业务逻辑、不删改控件 ID、不改测试断言、不删除现有功能入口；除“右下角”文案外不改写界面文案语义。
- 不新增依赖、不改 `Cargo.toml`、不引入图片/SVG/字体/emoji 资源文件。
- 不出现渐变、阴影、发光、玻璃拟态、装饰性动画；不出现第二个实心绿按钮；不出现全大写眉题、装饰性 01/02 编号、标题里单词变色/斜体、按钮箭头、emoji 图标。
- 不新增弹窗、快捷键、未实现的功能入口或假状态；不把“待开发”写成可用。
- 不碰 `local/maa-studio` 其他未提交改动（`assets/sortie/*`、`src/sortie.rs`、`src/story.rs`），不动 `main` 与其他 worktree；不 force push、不改历史；不打印或提交凭据。
- 不编造未执行的动作：没编译就写没编译，没截图就写未验证；视觉稿与实机差异如实列出。

### 10. 验收清单（逐项勾选并在汇报中给出证据）

- [ ] 仓库现有方式构建通过（记录命令与结果；无新增错误）。
- [ ] 现有测试通过（记录命令与结果）。
- [ ] 控件 ID 与业务分支未改动（用搜索/diff 证明）。
- [ ] 无新增 crate / 资源文件（`Cargo.toml` 与 lock 未改）。
- [ ] 实机截图（100% 与 150% DPI；至少日常页、设置页、市集全选项、最小 1040×640）：文字无重叠、无裁切、说明可展开、面板体可滚动。
- [ ] 日志：62 px 时间列右对齐等宽、竖分隔线、长行换行悬挂对齐、错误/警告/成功行着色正确。
- [ ] ADB 路径中段省略且末尾 `adb.exe` 完整，悬停/聚焦可读全路径。
- [ ] 复选框三种状态为自绘，无系统默认黑框残留。
- [ ] 全屏唯一实心松墨按钮为底栏「运行任务」；运行中为陶红停止按钮；禁用主按钮无实心绿。
- [ ] 任务列表“待开发”可辨且禁用（无悬停、不可勾选）；已接入任务选中行有左侧状态轨。
- [ ] 设置页使用说明 6 步完整、可滚动、步骤间发丝线、第 4 步为“右下角「运行任务」”。
- [ ] 对比度核对：正文级文字达到 §4 表值（≥ 4.5:1），未把 `disabled-text` 用于可用控件。
- [ ] 1040×640 最小窗口不重叠、不裁切、可滚动读完。
- [ ] 手感：键盘焦点可见（至少 Tab 可到达的按钮/输入/任务项）。

### 11. 汇报格式

完成后按以下结构汇报（简短、可核验）：
1. **改动摘要**：分支、提交哈希、改动文件（`src/ui.rs` 为主，如涉其他文件说明原因）。
2. **token 落地位置**：颜色/字阶/圆角/间距常量所在行号，以及字体回退处理。
3. **9 项修复状态表**：每项 = 已修复 / 未修复 / 部分，附截图路径或代码位置。
4. **验证记录**：构建命令与结果、测试命令与结果、截图路径（列出分辨率、DPI）；任何未执行项明确写“未验证”及原因。
5. **与视觉稿的已知差异**（如 GDI+ 字体渲染、hover 降级、平台字体差异）。
6. **未做事项 / 风险 / 建议下一步**。

### 12. 参考文件

- 规范：`docs/design/maaxxl-ui-style/README.md`；token：`docs/design/maaxxl-ui-style/tokens.json`；视觉稿：`docs/design/maaxxl-ui-style/preview/{daily,settings,styleboard}.{html,png}`、`preview/style.css`。
- 现状截图：`local/maa-studio/local/preview-check/rust-native/ui-*.png`。

---

## 附 A：短版风格提示词（给设计 / 绘图模型或快速对话）

```text
为一款 Windows 桌面自动化工具 MaaXXL 设计界面视觉，风格名「松岚 Pine Mist」：瓷雾底色 #F2F5F2，纸白 16px 圆角面板配 1px 细线 #E0E7E2，无阴影、无渐变；松墨绿 #0E6B4C 是全屏唯一实心强调色，只用于底部主按钮「运行任务」、已选复选框、选中任务行左侧 3px 状态轨与激活标签下划线；其余按钮为松雾底 #E8F3EE、白底描边或透明文字按钮。排版：西文 Segoe UI Variable / 中文 Microsoft YaHei UI，词标 19/600，面板标题 15/600，正文 13/1.7，日志正文 12.5/20，日志时间用 Cascadia Mono 10.5 等宽并固定在 62px 右对齐时间列，右侧接 1px 竖分隔线。三栏布局：左侧 256px 任务列表（8 个任务，自绘 18×18 圆角 6 复选框，选中行浅松绿底 + 1px #C7E0D4 描边 + 左侧松墨竖轨，线性单色 1.6px 图标，已接入为松墨文字，待开发为灰色禁用行）；中间弹性宽度的任务设置卡（说明最多 2 行可展开，执行设备列表为浅底圆角容器，每行带 7px 状态点和圆角状态签，输入框 36px 高圆角 9，主按钮 42px 高）；右侧 348px 运行日志（浅底圆角框，时间与正文分列，错误陶红 #A33A27、警告琥珀 #8A5300、成功松墨绿）；底栏左侧一句状态说明，右侧唯一实心主按钮带白色播放三角。状态语义只用三色：松墨=成功/就绪，琥珀=警告/待授权，陶红=错误/停止（运行中主按钮变陶红实心停止按钮）。整体冷静、可信、精确，留白充分；禁止：emoji 图标、彩色图标、渐变、阴影、全大写眉题、装饰性编号、按钮箭头、多个实心绿按钮。1200×800 默认窗口，最小 1040×640。
```

**负向提示词（如工具支持）**：emoji icons, colorful icons, gradients, drop shadows, glassmorphism, neon, purple SaaS template, uppercase kicker labels, decorative 01/02 numbers, multiple solid green buttons, gradient buttons, pill-shaped buttons, italic accent word in title, arrow in button text, colorful log text, blur, clutter, rounded cards with heavy shadow, dark mode. 

## 附 B：来源与许可

本提示词的方法论来自公开联网检索到的三份来源，配色、版式、图标路径与视觉稿为本项目原创（未复制任何来源的整段文本）：
- Anthropic `frontend-design`（`anthropics/skills`，Apache-2.0）：<https://github.com/anthropics/skills/blob/main/skills/frontend-design/SKILL.md> —— 两轮设计法、反 AI 生成感清单、one memorable element、文案口吻。
- `superdesigndev/superdesign`（仓库未声明明确许可 NOASSERTION，仅作方法参考）：<https://github.com/superdesigndev/superdesign/blob/main/system-prompt.txt> —— 4/8 pt 栅格、克制留白、层级表达、视觉稿不依赖外部图片。
- `Leonxlnx/taste-skill`（MIT）：<https://github.com/Leonxlnx/taste-skill/blob/main/skills/taste-skill/SKILL.md> —— 仪表盘从任务内部开始、答案与证据成对、跳过装饰、不编造功能、汇报缺口。

字体为 Windows 系统字体，随系统许可使用，不随仓库分发。