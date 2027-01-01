# MaaXXL Studio 界面规范

当前桌面界面的视觉语言与实现对照。样式唯一事实源是 `src/ui.rs` 中的颜色常量、`paint_*`、`draw_*` 与 `src/ui/daily_list.rs`、`src/ui/targets.rs` 的控件自绘函数；本文件记录设计口径并在实现变化时同步更新。

## 方向

面向 Windows 桌面工具（Win32 + GDI+，原生控件消息语义不变）的轻量改版，参考了 Fluent 2 的“减少视觉噪音、复用平台控件”、Linear 的层级克制与 Vercel Geist 的表面/描边体系。保留全部控件 ID、子类化方式、键盘与消息行为，以及 `tests/windows_preview.py` 依赖的几何关系；只重做视觉层与反馈层。

## 设计令牌（RGB）

| 用途 | 令牌 | 值 |
| --- | --- | --- |
| 背景渐变顶 / 底 | `BG_TOP` / `BG_BOTTOM` | 243,245,252 / 232,237,247 |
| 环境光晕 | `GLOW_A` / `GLOW_B` | 116,130,228 / 118,196,226 |
| 卡片表面 | `CARD` | 255,255,255（壁纸模式按透明度混合） |
| 内嵌表面 | `INNER_BG` | 247,249,253 |
| 细描边 | `HAIRLINE` | 228,233,242 |
| 卡片投影基色 | `SHADOW` | 28,40,74（多层低透明度偏移） |
| 主文字 | `INK` | 27,36,51 |
| 次文字 | `INK_2` | 73,81,103 |
| 辅助文字 | `MUTED` | 89,102,120 |
| 占位 / 弱提示 | `FAINT` | 130,144,164 |
| 主强调色 | `ACCENT` | 82,96,178 |
| 悬浮 / 按下 | `ACCENT_HOVER` / `ACCENT_PRESSED` | 90,104,190 / 58,70,152 |
| 深强调文字 | `ACCENT_DARK` / `ACCENT_DEEP` | 68,81,161 / 60,72,155 |
| 强调浅底 / 线 | `ACCENT_SOFT` / `ACCENT_LINE` | 234,237,252 / 195,201,238 |
| 边框 / 控件边 | `BORDER` / `PORT_BORDER` | 220,225,232 / 197,206,218 |
| 胶囊底 / 禁用字 | `PILL_BG` / `DISABLED_TEXT` | 232,236,241 / 154,168,186 |
| 警告态 | `WARN` / `WARN_DOT` / `WARN_SOFT` | 138,83,0 / 208,138,22 / 255,244,223 |

玻璃透明度仍由 `Glass` 六项（`veil` / `bar` / `card` / `border` / `option` / `soft`）按四档 UI 透明度换算；文字经 `readable()` 随透明度加深。无壁纸时背景为 64 段纵向渐变 + 三处柔和环境光（右上、左中、右下），在独立背景缓存位图 `paint_base` 中绘制，页面切换只重绘卡片层。

## 组件与交互

- **顶栏标签**：四个等宽标签（日常 / 自动战斗 / 工具 / 设置）改为圆角胶囊分段控件。选中为 `ACCENT_SOFT` 底 + `ACCENT_LINE` 边 + 轻微投影，配 16px 线性图标与 `ACCENT_DEEP` 半粗体文字；悬浮为 `INNER_BG`，按下为 `ACCENT_SOFT`。保留等宽铺满与原有控件 ID。
- **三栏布局（日常）**：任务列表、任务设置、运行日志各自为 16px 圆角浮动卡片（`gp_card`：5 层柔和阴影 + 1px `HAIRLINE`），替代原竖分隔线。卡片内字段为 `INNER_BG` 圆角 10 内芯 + 细描边；日志面板为圆角 12 内芯；窗口尺寸与 `Geometry` 不变。
- **任务行**：选中/聚焦行使用 10px 圆角 `ACCENT_SOFT` 底、`ACCENT_LINE` 描边、左侧 3px `ACCENT` 指示条和柔和投影；悬浮行为 `INNER_BG`。复选框圆角 5，选中实心 `ACCENT` + 白色勾，未选白底 + 中性描边。不支持的「仅设置」显示为右对齐小胶囊。所有任务仍由原生 owner-draw 按钮承载。
- **下拉框**：`PORT` 保留原生可编辑 `CBS_DROPDOWN`；`INSTANCE` / `APPLICATION` / `ROLE` / `DONE_LABEL` 统一为 `CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS`。闭合面由 `paint_combo_face` / `paint_port_button` 自绘为 10px 圆角 `INNER_BG` 表面 + 细描边 + 1.9px 折线箭头；悬浮提亮箭色，聚焦/展开为 `ACCENT` 描边与 `ACCENT` 箭，占位文案用 `MUTED`。列表项由 `draw_combo_option` 绘制，选中项为 7px 圆角 `ACCENT_SOFT` 底 + `ACCENT_LINE` 边 + 右侧勾。`ADD_TASK` 保持原生组合框但自绘为实心圆形加号按钮，依据启用、悬浮、按下、禁用切换填色。
- **按钮**：主按钮（`LOGIN`）为 12px 圆角实心 `ACCENT` + 柔和投影 + 白色播放三角图标，禁用退回浅灰蓝；悬浮 `ACCENT_HOVER`，按下 `ACCENT_PRESSED`，关机倒计时为 `WARN` 底。`ALL`/`NONE` 为白底细边按钮；模式/难度/透明度等 soft 选中态为 `ACCENT_SOFT` + `ACCENT_LINE` + `ACCENT_DEEP` 文字；`CLEAR` 为无边框幽灵按钮配垃圾桶图标，悬浮出现浅底。
- **设备列表**：选中设备行显示 10px 圆角白色卡片 + `ACCENT_LINE` 边 + 左侧 3px 指示条 + 投影，状态圆点外有 14px 浅色圆底，状态药丸在选中时反色为 `ACCENT` 底白字；空列表区域与 `INNER_BG` 内芯同色（`WM_CTLCOLORLISTBOX`）。
- **设置导航**：分类按钮为 11px 圆角胶囊，选中 `ACCENT_SOFT` 底 + 左侧 3px `ACCENT` 竖条 + 线性图标（插头 / 图片 / 刷新 / 信息），标题 `ACCENT_DEEP`、副标题 `MUTED`，悬浮 `INNER_BG`。
- **焦点与悬浮**：所有自绘按钮与下拉通过 `track_hover`（`TrackMouseEvent(TME_LEAVE)`）维护 `thread_local` 悬浮控件 ID 并重绘；键盘焦点不再使用亮蓝直角矩形，改为随控件圆角走 1.5–1.8px `ACCENT` 焦点环（主按钮为白色内环），列表行与加号按钮同样有圆角焦点环。
- **字体**：仍为 `Microsoft YaHei UI`，regular 13 / medium 13 / semibold 13 / small 12 / small_bold 12 / label_bold 12 / section 16 / title 20 / log 12，`DETAIL_BODY` 与 `PANEL_DESC` 度量不变。

## 不变量与验收

- 控件 ID、原生控件类、owner-draw 样式、Tab 顺序、键盘操作、`WM_SETTEXT` / `LB_*` / `CB_*` / `BM_*` 消息语义均保持不变。
- `tests/windows_preview.py` 全部窗口回归项通过，包括四标签几何、三栏布局、任务滚动与拖拽、设置导航、透明度四档与壁纸持久化、模拟 ADB 下的完整任务队列。
- 预览截图见 `preview/`（1200×800 @125% 缩放，1778×1144 物理像素，默认无壁纸状态；以实际运行为准）。

## 预览（真实运行截图）

以下截图由合并任务列表拖动排序/加号添加并通过 68 项回归后的 release 构建实际启动后，以 `work/ui-audit/shot.py` 依次切换标签页抓取（1778×1144 物理像素，默认无壁纸与 50% 透明度；示例设备来自本机 MuMu 与离线测试数据）：

![日常页](preview/daily.png)

![自动战斗页](preview/battle.png)

![工具页](preview/tools.png)

![设置页](preview/settings.png)

验收记录（2027-01-01）：`tests/windows_preview.py` 针对合并后的 release 构建 68 项全部通过（含四标签、三栏几何、任务滚动/拖动排序、加号添加、设置导航、下拉框原生消息、透明度四档亮度 247.5 / 232.7 / 215.9 / 196.1 与模拟 ADB 任务队列）；发布 ZIP 的验收结果以其最终解压复验为准。

## 历史参考

`docs/design/quiet-maa/`、`docs/design/aurora-glass/`、`docs/design/maaxxl-ui-style/`、`docs/design/daily-sortie/` 为此前的静态探索稿；其中 `maaxxl-ui-style` 的“禁止渐变/阴影/发光”条款已被本版按用户最新要求取代，仅作历史参考。
