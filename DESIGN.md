---
name: NovelForge
description: 面向长篇网文创作者的可恢复小说 Agent 工作台
colors:
  background: "hsl(190 42% 2%)"
  foreground: "hsl(195 24% 93%)"
  surface: "hsl(190 31% 4%)"
  surface-raised: "hsl(190 23% 7%)"
  border: "hsl(190 16% 15%)"
  muted: "hsl(190 17% 10%)"
  muted-foreground: "hsl(194 10% 58%)"
  accent: "hsl(198 30% 90%)"
  accent-foreground: "hsl(190 42% 4%)"
  risk: "hsl(43 78% 55%)"
  risk-foreground: "hsl(43 78% 68%)"
  blocker: "hsl(0 67% 62%)"
  pass: "hsl(151 39% 52%)"
  shadow: "hsl(0 0% 0%)"
  platform-rail: "#000405"
typography:
  body:
    fontFamily: "Inter, ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif"
    fontSize: "14px"
    lineHeight: "1.5"
    fontWeight: 400
    letterSpacing: "0"
  title:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "20px"
    lineHeight: "1.25"
    fontWeight: 600
    letterSpacing: "0"
  display:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "24px"
    lineHeight: "1.25"
    fontWeight: 600
    letterSpacing: "0"
  label:
    fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif"
    fontSize: "12px"
    lineHeight: "1.333333"
    fontWeight: 600
    letterSpacing: "0"
rounded:
  sm: "6px"
  md: "8px"
  lg: "16px"
  xl: "18px"
  pill: "9999px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "20px"
  2xl: "24px"
  3xl: "32px"
  4xl: "36px"
components:
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.accent-foreground}"
    rounded: "{rounded.pill}"
    padding: "0 20px"
    height: "44px"
  button-secondary:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.pill}"
    padding: "0 16px"
    height: "44px"
  button-compact:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "36px"
  button-icon:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.muted-foreground}"
    rounded: "{rounded.pill}"
    size: "40px"
  panel:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.xl}"
    padding: "20px"
  input:
    backgroundColor: "{colors.background}"
    textColor: "{colors.foreground}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "44px"
  status-chip:
    backgroundColor: "{colors.muted}"
    textColor: "{colors.muted-foreground}"
    rounded: "{rounded.md}"
    padding: "2px 8px"
---

# Design System: NovelForge

## Overview

**Creative North Star: “冷静的编辑室”**

NovelForge 是一个 Operate 模式的长篇小说生产工作台。视觉上把编辑室的秩序感转译为近黑平台壳、冷白文字、低对比描边和有限的状态色：界面应该帮助创作者持续判断章节阶段、Agent 状态、上下文和修订结果，而不是争夺注意力。色彩、间距和表面层次都服务于长时间阅读与重复操作。

第一屏优先呈现小说项目、当前章节、Director 协作入口和正文工作区。桌面端使用固定导航与双栏工作台，移动端收束为顶部横向导航和单列内容。NovelForge 只承载小说生产闭环；音乐、图像和视频生成不属于本系统的视觉或交互范围。

**Key Characteristics:**

- 近黑冷青底色，冷白正文和单一浅色强调色。
- 低对比 1px 描边配合 `surface` / `surface-raised` 的色调分层。
- 以章节生产状态、Agent 协作和可恢复操作为信息层级核心。
- 紧凑但可读的工具界面；390px 移动视口不产生横向溢出。

## Colors

色彩来自 `frontend/src/styles/tokens.css` 的 HSL 自定义属性。主色不是高饱和品牌色，而是接近冷白的编辑标记；风险、阻塞和通过状态只在对应反馈中出现。

### Primary

- **冷白编辑强调色** (`hsl(198 30% 90%)`): 用于主要行动按钮、当前进度、选中标签和锚定的工作台状态。它在近黑背景上提供明确但克制的行动对比。

### Secondary

- **风险琥珀** (`hsl(43 78% 55%)`): 用于可恢复的风险提示、任务恢复消息和需要用户留意但不一定阻塞的状态。
- **通过绿** (`hsl(151 39% 52%)`): 用于已保存、完成和成功反馈。

### Tertiary

- **阻塞红** (`hsl(0 67% 62%)`): 仅用于错误、冲突、失败任务和需要立即处理的提示。

### Neutral

- **平台背景** (`hsl(190 42% 2%)`): 页面根背景和输入区域背景。
- **平台侧栏黑** (`#000405`): 桌面固定侧栏的底色，和页面背景形成极小但可辨的分界。
- **工作台表面** (`hsl(190 31% 4%)`): 面板、卡片、按钮和对话框表面。
- **抬升表面** (`hsl(190 23% 7%)`): 输入控件、列表项、次级面板和 hover 层。
- **柔和底** (`hsl(190 17% 10%)`): 进度轨道、状态 chip、上下文条目和次级背景。
- **正文** (`hsl(195 24% 93%)`): 标题、正文和主要交互文字。
- **次级文字** (`hsl(194 10% 58%)`): 辅助说明、元数据、未选中标签和状态详情。
- **描边** (`hsl(190 16% 15%)`): 1px 分隔线、控件边框和面板边界。

### Named Rules

**冷白稀缺规则。** 强调色只标记当前行动和当前状态，不把每个可点击元素都染成亮色；普通操作优先使用表面色加描边。

**状态专色规则。** 风险、阻塞、通过色只表达对应状态，不用来装饰、标记导航或替代层级。

## Typography

**Display Font:** Inter（回退到 `ui-sans-serif`, system-ui）

**Body Font:** Inter（回退到 `ui-sans-serif`, system-ui, `-apple-system`, `BlinkMacSystemFont`, `Segoe UI`, sans-serif）

**Label/Mono Font:** 标签沿用 Inter；事件 ID、快照和 JSON 等技术值使用平台 `font-mono`。

**Character:** 字体是中性的编辑工具语气，字重承担层级，字距保持 `0`。中文正文不使用装饰性字体，不用大标题制造营销感。

### Hierarchy

- **Display**（600，24px，1.25）：小说项目标题和主要页面标题，桌面端可在小屏收束为 20px。
- **Headline**（600，20px，约 1.25）：场景标题、章节工作区标题和关键对话框标题。
- **Title**（600，18px，约 1.4）：恢复控制、列表面板和次级区块标题。
- **Body**（400，14px，约 1.5）：Agent 消息、辅助说明、字段标签和大多数工作台文字。
- **Label**（600，12px，约 1.333）：阶段导航、状态 chip、元数据和紧凑操作按钮；不强制大写。

### Named Rules

**编辑优先规则。** 标题只说明当前小说、章节或工作区；不要用超大字号挤压正文、对话和状态信息。

## Layout

应用壳在桌面端使用 230px 固定左侧栏和 64px 固定顶栏；主内容通过 `md:pl-[230px] md:pt-16` 避开壳层。侧栏包含 NovelForge 标识、当前项目、本地 SQLite 计数、主导航和主题/语言操作。主页面内容最大宽度为 1180px，编辑器使用 `px-4 py-5`，在大屏提升到 `px-9 py-9`。

Editor 以垂直生产流排列：项目进度头、任务状态、上下文操作、章节工作台、恢复控制、正文编辑与场景板。区块间距通常为 12px；面板内部使用 16–24px 内边距。项目进度头的阶段条使用横向滚动容器，避免阶段名称压缩。

`SeriesWorkbench` 桌面端默认采用 40/60 的左右双栏，中间为 8px 可拖拽分隔条；分栏比例持久化，允许范围为 30%–60%。工作台最小高度为 560px，左侧承载 Director 对话，右侧承载正文和大纲、钩子、人物、返修 Diff 等上下文标签页。视口宽度小于 1024px 时改为单列，移动端先显示对话再显示正文和上下文。

移动端最小宽度为 320px，390px 是核心验收视口。桌面侧栏替换为 sticky 顶部品牌行和可横向滚动的导航；按钮、输入框和文本区域保持稳定高度，正文不使用会导致文字逐字竖排的固定窄列。页面根和主工作区都使用 `min-w-0`，横向滚动仅允许出现在明确的导航或阶段条内。

## Elevation & Depth

系统采用“平面优先、表面分层”的深度策略，不使用渐变和装饰性浮层。`background`、`surface`、`surface-raised` 和 `muted` 的冷青黑色差提供主要层级；1px 边框定义可操作边界。阴影只用于大型工作台、对话框和通知，让它们从页面流中被识别出来。

### Shadow Vocabulary

- **Panel** (`0 1px 2px hsl(var(--shadow) / 0.08), 0 12px 32px hsl(var(--shadow) / 0.08)`): 新建小说对话框和通知等独立浮层。
- **Workbench** (`inset 0 1px 0 hsl(var(--foreground) / 0.025), 0 24px 72px hsl(var(--shadow) / 0.2)`): Editor 的主要工作台面板。
- **Series workbench** (`0 28px 80px hsl(var(--shadow) / 0.22)`): Director/正文双栏工作台的外层容器。

### Named Rules

**平面默认规则。** 普通列表项、按钮和输入框不依赖阴影表达层级；只有跨越页面流的面板或反馈浮层才使用阴影。

## Shapes

主要工作台和项目进度容器使用 18px 圆角；侧栏项目卡使用 16px；普通面板和输入控件使用 8px；紧凑列表、标签和导航 tab 使用 6px；主要行动、状态切换和工具图标使用全圆角。所有表面默认配 1px `border`，不使用描边渐变或多层装饰边框。

表单字段以 `background` 作为底色、`surface` 作为父面板，获得焦点时使用统一的 2px accent ring 和 background offset。文本区域允许垂直调整大小；固定格式的工具栏、按钮和状态条保持稳定尺寸，避免交互时布局跳动。

## Components

### Buttons

按钮是编辑工具中的明确动作，图标使用 Lucide 并和文字一起提供语义。

- **Primary:** `accent` 背景、`accent-foreground` 文字、44px 高、20px 水平内边距、全圆角；用于“请求写作”“创建”等推进型动作。
- **Secondary:** `surface` 背景、`border` 描边、44px 高、16px 水平内边距、全圆角；用于导出、恢复和并列操作。
- **Compact:** 36px 高、12px 水平内边距、6–8px 圆角、12px 标签；用于字数设置、阶段操作、标签页和列表动作。
- **Icon:** 40px 方形、全圆角、`surface` 背景和低对比描边；用于主题、语言、更多和关闭等熟悉图标动作，必须提供可访问名称和 tooltip/title。
- **Hover / Focus / Disabled:** hover 只提升表面或文字对比；focus 使用 accent ring；disabled 降低不透明度并禁止光标，不改变布局尺寸。

### Chips

状态 chip 使用 `muted` 背景、次级文字、6–8px 圆角和 2px/8px 内边距。阶段条和 tab 使用全圆角轨道，当前项用低透明白层或 accent，未选中项保持 muted-foreground。风险、阻塞和通过 chip 使用对应语义色的低透明背景与描边。

### Cards / Containers

- **项目和工作台面板:** `surface` 背景、18px 圆角、1px border，通常 16–24px 内边距；主要 Editor 面板附带 Workbench 阴影。
- **次级容器:** `surface-raised` 背景、8px 圆角和 12–16px 内边距，用于实时预览、场景列表、表单分组和恢复操作。
- **上下文条目:** `surface` 或 `muted` 背景，6px 圆角，条目之间使用 8px 间距；占位人物使用虚线描边。
- **边界:** 卡片用于单个工作模块或重复条目，不把页面的每个区块再套成卡片。

### Inputs / Fields

输入框和文本区域使用 `background` 底色、`border` 描边、8px 圆角、14px 文字；单行输入高度 44px，正文草稿区域最小高度 320px，实时预览保持可滚动。

- **Focus:** `focus-ring` 统一提供 2px accent ring 和 background offset。
- **Error:** `blocker` 的低透明背景、30% 描边和阻塞色文字；错误信息紧邻相关字段或操作。
- **Disabled:** 保留原有边界和尺寸，以降低不透明度表达不可用，不通过收缩控件或隐藏标签表达。

### Navigation

桌面导航是 230px 固定侧栏中的纵向图标加文字按钮，按钮高 44px、6px 圆角；当前项使用极低透明白层和正文色，普通项透明底，hover 使用 `surface-raised`。移动导航移到 sticky 顶部，按钮保留稳定宽度并允许横向滚动；不要把六个导航项压缩进狭窄的一行。

### Series Workbench

这是 NovelForge 的签名组件：外层 18px 圆角和深层阴影，顶部提供 Agent 状态、Markdown 导出和上下文 tab；中部是 40/60 可调整双栏。左侧 Director 对话支持消息时间线、引用、快捷回复、输入和思考状态；右侧呈现流式正文、标注、字数和大纲/钩子/人物/返修 Diff 上下文。移动端改为单列但保留同样的操作顺序和恢复能力。

### Alerts & Recovery

任务状态条、toast、冲突和失败提示采用语义色而非额外图形装饰。恢复面板把取消、重试、重新加载和保留本地副本作为并列的紧凑操作，并显示当前任务或草稿的可恢复状态；错误、冲突和审批提示必须保留可读正文，不只显示颜色。

## Do's and Don'ts

### Do:

- **Do** 使用 `tokens.css` 中的 HSL 自定义属性，并通过 Tailwind 语义色名引用，不在新页面另起一套颜色。
- **Do** 用 `surface` / `surface-raised` / `muted` 建立层次，用 1px `border` 保持工作台边界清晰。
- **Do** 保持标题、章节、Agent 状态和恢复操作在第一屏可扫描；主要动作使用图标加文字并提供可访问名称。
- **Do** 在桌面使用固定侧栏和可调整双栏，在 1024px 以下切换单列，并在 390px 视口验证无横向溢出。
- **Do** 对 loading、streaming、error、conflict、empty 和 recovery 状态使用现有组件语气与语义色。
- **Do** 为焦点、键盘操作和 reduced motion 保留清晰且稳定的状态反馈。

### Don't:

- **Don't** 引入紫色或高饱和渐变、装饰性光晕、营销型 hero 或与小说生产无关的图片背景。
- **Don't** 把音乐、图像或视频生成能力写进 NovelForge 的导航、编辑器或状态色体系。
- **Don't** 用阴影、颜色或圆角堆叠出嵌套卡片；只有真正独立的工作模块才使用面板容器。
- **Don't** 用固定窄列、不可滚动的阶段条或强制五列布局压缩中文内容；移动端优先单列和明确的横向导航。
- **Don't** 用颜色单独表达风险、通过或阻塞；同时提供文字、图标或可读状态说明。
- **Don't** 把技术差异当成视觉差异的理由；新界面应继续遵守 Sheengo 冻结基线已经确认的结构、文案语气和响应式行为。
