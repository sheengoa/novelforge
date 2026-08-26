# NovelForge V2 前端设计规格

## 1. 产品形态

NovelForge V2 是一个**多 Agent 群聊协作写小说的工作台**。用户打开应用后看到的第一屏是左右分屏布局：左边是 Agent 群聊面板，右边是正在写作的小说正文预览。多个 AI Agent 在群聊中讨论章节方向、世界观设定、情节编排、文风打磨，用户直接在群聊输入框中发指令参与协作。

---

## 2. 页面布局

### 2.1 整体结构（桌面端，≥1024px）

```
┌──────────────────────────────────────────────────────────────────┐
│  顶部栏（高度 52px）                                               │
│  [NovelForge] [📖 烬皇 ▾]                  [开始连载] [导出本章] │
├──────────────────────────────────────────────────────────────────┤
│  已写 8 章 · 38,240 字                                            │
├───────────────────────────┬──────────────────────────────────────┤
│                           │  Tab: [正文] 大纲 钩子 人物 Diff 世界观 剧情线 字数 │
│  群聊协作面板（左侧 40%）  ├──────────────────────────────────────┤
│                           │                                      │
│  ┌ 群聊头部 ────────────┐ │  # 第八章 烬出东山                   │
│  │ 🟢 群聊协作 [6 Agent]│ │                                      │
│  │   ▲ 点击弹出详情      │ │  林烬走出债炉时，天还没亮。            │
│  └─────────────────────┘ │                                      │
│                           │  ┌ 连续性检查 批注 ────────────────┐  │
│  ┌ 大纲规划 Agent ─────┐ │  │ 铜钱变化对应世界观规则...       │  │
│  │ 第八章大纲已生成...   │ │  └────────────────────────────────┘  │
│  └─────────────────────┘ │                                      │
│                           │  山路两侧的灌木挂着露水...            │
│  ┌ 主编 Agent ─────────┐ │                                      │
│  │ 第七章核心冲突扎实... │ │  ┌ 审稿 批注 ────────────────────┐  │
│  └─────────────────────┘ │  │ 此处埋下黑袍人线索...            │  │
│                           │  └────────────────────────────────┘  │
│  ┌ 主编 · 需要确认 ────┐ │                                      │
│  │ [确认拆分][保持]     │ │  他选了野径。                        │
│  └ 干预卡片 ────────────┘ │                                      │
│  ┌ 用户消息 ───────────┐ │                                      │
│  │           同意，继续  │ │  他选了野径。                        │
│  └─────────────────────┘ │                                      │
│                           │  ⋯ 写作进行中 ⋯                      │
│  [展开大纲] [总纲引导]    │                                      │
│  ┌ 输入区 ─────────────┐ │                                      │
│  │ [开始写第八章...][发送]│                                      │
│  └─────────────────────┘ │                                      │
└───────────────────────────┴──────────────────────────────────────┘
```

### 2.2 分屏比例

- 左侧（群聊协作）默认占 **40%**，可拖拽调整范围 30%-60%
- 右侧（正文预览）占剩余空间
- 分屏比例持久化到 `localStorage`，key: `novelforge.workbench.splitPercent`
- 中间有 8px 宽的可拖拽分隔条，hover 时高亮

### 2.3 移动端（<768px）

群聊和正文面板上下堆叠，各占一半屏幕高度，不显示可拖拽分隔条。

---

## 3. 各区域详细规格

### 3.1 顶部栏

**组件位置**: `frontend/src/app/AppShell.tsx` 内的 header 区域，或者新建一个 `EditorTopBar` 组件。

**内容**:
- 左侧：NovelForge Logo + 当前小说名称（带下拉箭头，点击可切换小说）
- 右侧：`[开始连载]` 主操作按钮（强调色填充）+ `[导出本章]` 按钮
- **点击行为**（触发 V2 Team 连载生产流程）：
  1. 调用 `produceNextChapterPlan(novelId)` → 后端根据总纲确定下一章号、生成生产计划。可能返回 `pending_intervention`（干预），管线暂停等待人工确认
  2. **若有干预**：在群聊面板中显示干预卡片（见 §3.2 干预消息），用户做出决策后调用 `resolveIntervention(novelId, interventionId, { decision, decision_note? })` 继续管线。点击不同决策选项（如「确认拆分」「保持原计划」等）即完成解决
  3. **若无干预**（或干预已解决）：检查章节是否已存在，不存在则调用 `createChapter` 创建；若存在则复用
  4. 调用 `startV2ChapterWrite(novelId, chapterId, request)` → 启动 Team 团队写作 job
  5. 监听 WebSocket 流式推送写作进度和正文内容
- 按钮在写作进行中变为「写入中...」（置灰），同时旁边显示 `[取消写作]` 按钮
- 点击 `[取消写作]` → 调用 `cancelJob(writeJobId)` 中止当前写作 job → 按钮恢复为「开始连载」

**行为**:
- 点击小说名称可弹出下拉列表，列出所有已创建的小说，点击切换
- 页面不设左侧导航栏，全宽布局

### 3.2 群聊协作面板（左侧）

**组件**: 已存在 `frontend/src/components/AgentChatPanel.tsx`，由 `SeriesWorkbench` 渲染。

**消息格式**:
```typescript
type AgentMessage = {
  id: string;
  role: string;        // "Director" | "Outliner" | "Writer" | "Auditor" | "Continuity" | "Polisher" | "User"
  text: string;
  timestamp: string;   // "HH:MM" 格式
  quote?: string | QuoteRef;  // 引用正文段落（AgentQuote 类型）
  command?: string;    // 斜杠命令，如 "/outline"
};
```

**消息头像颜色规则**（Agent 名称 -> 颜色）:
- `Director`（主编） → `#c44233`（朱砂红）
- `Outliner`（大纲规划） → `#3a6a9e`（钢蓝）
- `Writer`（写手） → `#5b7a4c`（松绿）
- `Auditor`（审稿） → `#d97706`（琥珀）
- `Continuity`（连续性检查） → `#7c3aed`（紫罗兰）
- `Polisher`（润色） → `#8b6d4a`（赭石棕）
- `User` → `#7c6ba0`（紫灰），消息气泡靠右对齐

项目中实际定义在 `AgentKind` 枚举（`agent_runtime.rs`），共 6 个活跃角色。

**消息气泡样式**:
- Agent 消息：背景色 `#f4f0ea`，左对齐，圆角 10px，左上角收为 2px
- 用户消息：背景色 `#ede8f2`，右对齐，圆角 10px，右上角收为 2px
- 气泡内文字 0.88rem，行高 1.65

**头像**: 32px 圆形，显示 Agent 角色简称（编/纲/写/审/连/润/我），白色文字，背景色对应 Agent 颜色

**快捷回复**: 消息列表下方显示一排快捷按钮（`AgentQuickReply[]`），点击填入输入框。按钮样式：小号边框按钮，圆角 6px。

**输入区**:
- 输入框：flex-1，圆角 10px，背景色 `#faf8f3`，placeholder "输入指令或与 Agent 讨论…"
- 发送按钮：背景色 `#c44233`，白色文字，圆角 10px
- 支持斜杠命令：`/outline`、`/guide`、`/revise`
- 当有正文引用时，输入框上方显示引用预览条（朱砂左边框 + 淡红背景），展示被引用文字摘要，右侧有 × 按钮可清除引用

**正文引用功能**:
- 用户在右侧正文面板中滑动选中文字后，选区结束位置附近弹出浮动按钮「引用修改」
- 按钮背景朱砂色、白色文字、圆角、带向下三角箭头，从选中结束位置上方弹出
- 点击「引用修改」后：引用文字显示在群聊输入框上方的引用预览条中，输入框自动获得焦点
- 点击页面其他区域或清除选区后，浮动按钮消失
- 引用内容随下一条消息一起发送到群聊中，作为该消息的 `quote` 字段

**干预消息（Intervention Card）**:

当 `produceNextChapterPlan` 返回 `pending_intervention` 时，群聊中显示主编发出的干预卡片，管线暂停等待用户决策。

- **位置**：出现在群聊消息流中，位于最新消息下方
- **外观**：左侧 3px 橙色边框（`#d97706`），淡黄渐变背景（`#fefce8 → transparent`），与聊天消息区分
- **头部**：`主编 · 需要确认` 橙色标签 + 干预类型标签（如「节奏分配」「大纲展开」「人物变更」）
- **正文**：干预描述文字，说明管线暂停原因和需要决策的事项
- **操作按钮**：一行决策按钮，对应 `PendingInterventionDto.actions` 数组。首个 action 为强调样式（橙色填充），其余为边框按钮
- **行为**：
  - 点击任一决策按钮 → 调用 `resolveIntervention(novelId, interventionId, { decision: action, decision_note? })`
  - 解决后按钮区替换为确认文字（如「已选择：确认拆分 — 继续执行管线」）
  - 短暂延迟后自动进入写作阶段（§3.1 步骤 3）
- **干预类型及示例**：
  - `pacing_allocation`（节奏分配）—— 建议调整 Beat 篇幅分配或拆分章节
  - `outline_expansion`（大纲展开）—— 大纲中某 Arc/Beat 需要细化后才可继续
  - `character_change`（人物变更）—— 检测到人物弧段进展需要人工确认

**群聊头部**:
- 标题 "群聊协作"，前有一个绿色脉冲圆点（表示 Agent 在线）
- 右侧显示 "6 位 Agent 在线" 标签，可点击弹出下拉面板
- Agent 弹出面板显示全部 6 个 Agent 的名称、角色、运行状态（工作中/空闲），绿点表示在线，灰点表示空闲。点击面板外区域自动关闭。
- 6 个 Agent：`Director`（主编）、`Outliner`（大纲规划）、`Writer`（写手）、`Auditor`（审稿）、`Continuity`（连续性检查）、`Polisher`（润色）。定义在 `agent_runtime.rs` 的 `AgentKind` 枚举。

### 3.3 右侧面板

右侧面板由两部分组成：顶部的 Tab 切换栏 + 下方的可切换内容区。

**Tab 切换栏**:
- 7 个内容 Tab：`正文` | `大纲节点` | `钩子/伏笔` | `人物速览` | `返修 Diff` | `世界观` | `剧情线`，默认选中「正文」
- 选中 Tab 背景朱砂色、白色文字；未选中 Tab 为边框按钮，hover 时边框变朱砂色
- Tab 栏最右侧显示字数统计和章节状态

**正文面板（默认 Tab）**:

**正文排版**:
- 字体：衬线字体（`Noto Serif SC`, `Source Han Serif SC`, `Songti SC`, `SimSun`, `KaiTi`, serif）
- 字号：1.05rem，行高：2
- 段落首行缩进 2em，段落间距 14px
- 章节标题：1.5rem，加粗，居中
- 章节编号：0.85rem，灰色，居中

**Agent 批注（内嵌标注）**:
```typescript
type ManuscriptAnnotation = {
  id: string;
  start: number;       // 正文中的起始字符位置
  end: number;         // 正文中的结束字符位置
  severity: "fatal" | "important" | "world_rule" | "suggestion";
  agent: string;       // Agent 名称
  category: string;    // 批注类别标签，如 "伏笔回收"、"暗线埋入建议"、"文风建议"、"规则冲突"
  message: string;     // 批注内容
  suggestion?: string; // 修改建议
};
```

**标注条渲染结构**:

```
┌ Agent角色 · 批注类别 ────────────────────────────────────────────┐
│ 批注正文内容...                                                   │
└──────────────────────────────────────────────────────────────────┘
```

- **头部**：`Agent角色 · 批注类别`，Agent 名称用该 Agent 专属色加粗（0.78rem），`·` 分隔后跟类别标签
- **正文**：批注文字，0.82rem，`--text-secondary`，`--font-body`
- **左边框**：3px 实线，颜色 = 标注 Agent 的专属色（非 severity 决定）
- **背景**：左到右渐变，从 Agent 专属淡化色过渡到 transparent。如 Continuity 用 `#f5f0ff → transparent`，Auditor 用 `#fefce8 → transparent`
- **间距**：上下 margin 18px，内边距 10px 14px，右侧圆角 `var(--radius-sm)`
- **位置**：插入在相关正文段落下方
- **不可选中**：`user-select: none`，防止与正文选中引用功能冲突

**常见标注类别**（按 Agent）:
- `主编` → 情节警告、结构建议、节奏把控
- `大纲规划` → 节拍偏离、章节结构、弧线校准
- `写手` → 段落润色、对话优化、描写建议
- `审稿` → 暗线埋入建议、文风建议、重复用词、节奏问题
- `连续性检查` → 伏笔回收、规则冲突、人物一致性、时间线校验
- `润色` → 替换建议、句式优化、用词精修

**流式生成**: 当 Agent 正在生成正文时，新文字以打字机效果逐字出现，光标闪烁。生成完成后触发完成动画。

**大纲节点面板**:
- 默认显示「当前章节视图」：顶部有章节选择器和「查看总纲」按钮
- 节拍按所属弧分组，每个弧显示弧编号、弧标题、章节范围、弧摘要
- 节拍卡片：anchored 用实线 + 朱砂左边框，floating 用虚线边框。当前章节的节拍高亮（暖色背景 + chapter-tag 朱砂标签）
- 节拍元信息：所属章节号、anchored/floating 状态、beat 类型标签
- 点击「查看总纲」切换到总纲全貌视图：顶部显示总纲标题 + premise + 统计（N 弧 · N Beats · 已锚定/浮动），下方完整展开所有 Arc 及其所有 Beat
- 点击「返回当前章」切回当前章节视图
- 切换章节下拉框可查看不同章节的节拍分布

大纲后端数据模型为三层：**总纲 (MasterOutline) → 弧 (Arc) → 节拍 (MasterBeat)**。Beat 通过 `chapter_slot` 字段映射到具体章节号，anchored=true 表示已锁定到该章节，anchored=false（floating）表示待锚定。

**钩子/伏笔面板**:
- 从大纲数据（`outlineNodes`）中各 Beat 的 `foreshadowing` 字段提取伏笔列表，跨弧去重汇总
- 列表布局，每项显示：伏笔描述 + 状态标签（本章回收/已回收/待定/第 N 章回收等）
- 状态标签颜色：已回收 = 绿色，本章回收 = 朱砂色高亮，待定 = 灰色

**人物速览面板**:
- 从 `GET /api/novels/{id}/characters` 获取 `CharacterResponse[]` 数据
- 列表布局，每项显示：人物名称（加粗）、当前状态（出场中/已退场/未出场）、所属弧段标签
- 底部显示人物关系标签（如 "师徒"、"敌对"、"同盟"），用小号圆角标签展示

**返修 Diff 面板**:
- 前后对比：红底显示原稿，绿底显示修订
- 支持 accept/revert 操作按钮

**世界观面板**:
- 从 `GET /api/novels/{id}/world-bible` 获取 `WorldBibleResponse` 数据
- 四个折叠分区，默认展开第一个：
  - **世界观设定** (`settings`)：条目列表，每条显示名称 + 摘要文字
  - **世界规则** (`rules`)：条目列表，每条显示规则名称 + 触发条件简述
  - **地点** (`locations`)：卡片网格，每张显示地名 + 简短描述
  - **时间线** (`timeline`)：纵向时间轴，每节点显示时代/年份 + 事件简述
- 条目字号 0.85rem，标题加粗，描述使用 `--text-secondary` 色
- 底部显示版本号 `version`（小字灰色）
- 注意：此面板为只读速览，编辑功能通过跳转到独立 `WorldBible` 页面（`/world-bible`）完成

**剧情线面板**:
- 从 `GET /api/novels/{id}/outline` 获取总纲数据，以弧（Arc）为单位展示剧情线走向
- 列表布局，每项显示：
  - 弧编号 + 弧标题（如 "Arc 1 · 烬起东山"）
  - 弧摘要（1-2 行，超出省略）
  - 章节区间标签（如 "第 1-8 章"）
  - 该弧下 Beat 数量统计（已锚定数 / 总数）
- 点击弧卡片可展开查看该弧下所有节拍概要
- 底部显示关联的人物数量和伏笔数量
- 注意：此面板为剧情线速览，完整的系列规划功能通过跳转到独立 `PlotLines` 页面（`/plot-lines`）完成

**工具栏**:
- `[导出本章]` 按钮在顶部栏右侧
- 字数统计在 Tab 栏右侧显示：`当前字数 / 目标字数范围 字`（如 `487 / 7,000–10,000 字`）

**章节字数目标设置**:

点击字数统计区域弹出设置面板，可针对当前章节调整字数目标。

- **触发**：hover 显示 ⚙ 图标提示，点击弹出 Popover 面板
- **面板内容**：
  - 最低字数输入框（默认值 = 小说级 `default_length_target_min`，通常 7,000）
  - 最高字数输入框（默认值 = 小说级 `default_length_target_max`，通常 10,000）
  - 提示文字："默认继承小说设置 7,000–10,000"
  - 保存 / 取消按钮
- **行为**：
  - 保存后更新 `UpdateChapterRequest.length_target_min/max` → 调 `PUT /api/novels/{id}/chapters/{id}`，同时 Tab 栏字数目标即时刷新
  - 点击面板外区域自动关闭
  - 新建章节时通过 `CreateChapterRequest.length_target_min/max` 传入初始值
- **后端对应**：`CreateChapterRequest` / `UpdateChapterRequest` 均支持 `length_target_min: Option<u32>` 和 `length_target_max: Option<u32>`；`write_v2_chapter` 从 chapter plan 的 `length_target` 提取目标字数控制写作输出

### 3.4 写作进度指示器

**位置**: 顶部栏下方、分屏工作台上方，高度 32px，固定不可折叠。

**内容**: 展示 V2 Team 连载生产的累积进度：
- 左侧：`已写 N 章`（N = `listChapters` 返回的章节总数）
- 中间：细进度条（高 3px，朱砂填充，百分比 = 已写章数 / max(已写章数, 估计总章数)），仅当已写 ≥ 2 章时显示
- 右侧：`N 字`（从 `listChapters` 聚合所有章节的 `word_count` 求和，与 ASCII 图中 `38,240 字` 格式一致）

**衍生规则**:
- 无章节时（N = 0）：不显示该指示器
- 每次「开始连载」完成一章后，重新调用 `listChapters` 刷新数据
- 全部数据来自 `listChapters` API，不需要 `localStorage` 持久化

**实现**:
```tsx
// Editor 中计算
const chapterCount = loadedChapters.length;
const totalWords = loadedChapters.reduce((sum, ch) => sum + (ch.word_count ?? 0), 0);
const estimatedTotal = Math.max(chapterCount, 20); // 默认估计 20 章
const progressPct = Math.round((chapterCount / estimatedTotal) * 100);
```

---

## 4. 配色系统

```css
--bg:            #faf8f3;  /* 页面底色，暖白宣纸调 */
--surface:       #ffffff;  /* 面板/卡片表面 */
--border:        #e8e2d9;  /* 边框和分隔线 */
--text-primary:  #1a1815;  /* 正文文字 */
--text-secondary:#6b6560;  /* 辅助文字 */
--text-muted:    #9a948c;  /* 占位/禁用文字 */
--accent:        #c44233;  /* 朱砂红，主强调色 */
--accent-dim:    #f2e8e6;  /* 强调色的淡化背景 */

/* Agent 专属色 */
--agent-director:    #c44233;  /* 主编 */
--agent-outliner:    #3a6a9e;  /* 大纲规划 */
--agent-writer:      #5b7a4c;  /* 写手 */
--agent-auditor:     #d97706;  /* 审稿 */
--agent-continuity:  #7c3aed;  /* 连续性检查 */
--agent-polisher:    #8b6d4a;  /* 润色 */

/* 消息气泡 */
--chat-bubble-agent: #f4f0ea;  /* Agent 消息背景 */
--chat-bubble-user:  #ede8f2;  /* 用户消息背景 */
```

---

## 5. 字体系统

```css
--font-display: "Noto Serif SC", "Source Han Serif SC", "Songti SC", "SimSun", "KaiTi", serif;
--font-body:    "Noto Sans SC", "Source Han Sans SC", "PingFang SC", "Microsoft YaHei", sans-serif;
```

- 正文内容使用 `--font-display`（衬线，适合长文阅读）
- UI 控件、聊天消息使用 `--font-body`（无衬线，清晰可辨）

---

## 6. 状态管理改动

### 6.1 sessionStore（`frontend/src/stores/sessionStore.ts`）

**改动**: `loadPersistedSession()` 中的 fallback `currentPage` 从 `"dashboard"` 改为 `"editor"`:

```typescript
const fallback: PersistedSessionState = {
  version: 1,
  currentNovelId: null,
  currentNovelName: "Ember Ascendant",
  currentPage: "editor",   // 改这一行
  language: "zh",
  theme: "light",
};
```

`currentPage` 校验逻辑中，当 persisted page 不在合法值集合中时回退到 `fallback.currentPage`（即 `"editor"`）。已有合法页面值的 session 不做迁移。

### 6.2 editorStore（`frontend/src/stores/editorStore.ts`）

**改动**: 删除 `currentChapterKey` 和 `currentSceneTitleKey` 这两个存储 demo 翻译 key 的字段。保留 `currentSceneId`、`draft`、`sceneDrafts`、`saveState` 及对应的 setter。

类型变更后:
```typescript
type EditorState = {
  currentSceneId: string;
  draft: string;
  sceneDrafts: Record<string, string>;
  saveState: SaveState;
  setCurrentScene: (sceneId: string) => void;
  setDraft: (draft: string) => void;
  markSaved: () => void;
};
```

保留 `editorScenes` 数组和 demo 初始草稿数据，但仅用于测试夹具，不在生产 UI 中作为默认值渲染。

### 6.3 AppShell（`frontend/src/app/AppShell.tsx`）

**改动**: `listNovels()` 自动选中第一本小说后，同时将页面切到 `editor`:

```typescript
if (response.novels.length > 0 && !selectedNovel) {
  const [firstNovel] = response.novels;
  setCurrentNovel(firstNovel.novel_id, firstNovel.title);
  setCurrentPage("editor");  // 新增这行
}
```

新建小说成功后:
```typescript
setCurrentNovel(created.novel_id, created.title);
setCurrentPage("editor");  // 确保已有
setIsCreatingNovel(false);
```

---

## 7. Editor 页面重构（`frontend/src/pages/Editor.tsx`）

### 7.1 渲染顺序

当前 Editor 渲染了很多旧面板（标题栏、恢复控制、场景草稿、实时生成预览等）。重构后的 JSX 结构为:

```tsx
return (
  <div className="flex min-h-[calc(100dvh-0px)] w-full flex-col">
    {/* 主区域：V2 工作台（第一视觉层，撑满整个内容区） */}
    {currentNovelId ? (
      <SeriesWorkbench
        novelTitle={currentNovelName}
        chapterTitle={selectedChapterTitle}
        chapterId={currentChapterId}
        manuscriptText={chapterPreviewText ?? ""}
        annotations={visibleAnnotations}
        messages={agentMessages}
        agents={agentStatuses}
        wordCountTarget={chapterWordCountTarget}
        outlineNodes={workbenchOutlineNodes}
        hooks={workbenchHooks}
        characters={workbenchCharacters}
        relatedWorldRules={relatedWorldRules}
        worldBible={worldBibleData}
        revisionDiffHunks={revisionDiffHunks}
        pendingIntervention={pendingIntervention}
        onResolveIntervention={handleResolveIntervention}
        interruption={liveGenerationInterruption}
        isManuscriptStreaming={liveGenerationStatus === "streaming"}
        quickReplies={directorQuickReplies}
        onSendMessage={handleSendAgentMessage}
        onAcceptRevisionHunk={...}
        onRevertRevisionHunk={...}
      />
    ) : (
      <EditorEmptyState onCreateNovel={...} />
    )}

  </div>
);
```

旧版 Editor 顶部的大标题区域（"起草工作台"标题、章节描述文字、提交/预览/字数设置等操作按钮）全部移除。顶部栏（Logo + 小说选择 + 开始连载/导出本章按钮）由 `AppShell` 渲染。

### 7.2 章节标题来源

`selectedChapterTitle` 的取值逻辑（优先级从高到低）:

```typescript
const selectedChapterTitle = (() => {
  // 1. 从章节列表中按 chapter_id 匹配当前章标题
  const fromList = loadedChapters.find(
    (ch) => ch.chapter_id === currentChapterId
  )?.title;
  if (fromList) return fromList;

  // 2. 空状态占位
  return "未命名章节";
})();
```

> 注意：`CurrentReadModel` 类型不含 `chapter_promise` 字段。章节标题的唯一来源是 `listChapters` 返回的 `ChapterResponse.title`。

不再从 `editorStore` 的 `currentChapterKey`（翻译 key）取值。不再渲染 `editor.demo.chapterSeven.title` 等 demo 文案。

### 7.3 `loadChapterPreview` 改动

在 `loadChapterPreview()` 中将 `listChapters` 的返回结果保存到组件 state，供标题取值使用：

```typescript
const [loadedChapters, setLoadedChapters] = useState<ChapterResponse[]>([]);
```

---

## 8. SeriesWorkbench 组件改动（`frontend/src/components/SeriesWorkbench.tsx`）

### 8.1 布局调整

**当前问题**: `SeriesWorkbench` 的根容器用 `rounded-lg border` 包裹，像一个嵌入卡片，且最小高度 `680px`。

**改为**: 去掉外层 `rounded-lg border` 卡片包裹和 `min-h-[680px]` 固定高度，让工作台撑满主内容区。分屏 grid 通过 inline style 设 `gridTemplateColumns` 以支持 JS 动态比例：

```tsx
<div
  data-testid="series-workbench-layout"
  className="grid min-h-0 gap-0"
  style={{
    gridTemplateColumns: `${splitPercent}% 8px minmax(0, 1fr)`,
  } as CSSProperties}
>
```

### 8.2 右侧面板 Tab 切换

7 个内容 Tab（正文/大纲节点/钩子伏笔/人物速览/返修 Diff/世界观/剧情线）统一在右侧面板中切换，默认显示「正文」。`SeriesWorkbench` 的 `StreamingManuscriptPanel` 内部实现 Tab 切换逻辑，接受各 Tab 所需数据并渲染对应面板。

### 8.3 新增/变更 Props

`SeriesWorkbench` 组件需新增以下 props 以支持右侧 Tab 面板：

```typescript
type SeriesWorkbenchProps = {
  // ... 现有 props 保持不变 ...
  /** 大纲节点数据（总纲 → Arc → Beat 三层），供「大纲节点」Tab 渲染 */
  outlineNodes?: WorkbenchOutlineNode[];
  /** 钩子/伏笔列表，供「钩子/伏笔」Tab 渲染 */
  hooks?: WorkbenchHook[];
  /** 人物速览数据，供「人物速览」Tab 渲染 */
  characters?: WorkbenchCharacter[];
  /** 关联世界规则，供正文批注引用 */
  relatedWorldRules?: RelatedWorldRule[];
  /** 世界观数据（WorldBibleResponse），供「世界观」Tab 渲染 */
  worldBible?: WorldBibleResponse;
  /** 返修 Diff 列表，供「返修 Diff」Tab 渲染 */
  revisionDiffHunks?: RevisionDiffHunk[];
  /** 当前待解决的干预（管线暂停时非 null），供群聊中渲染干预卡片 */
  pendingIntervention?: PendingInterventionDto | null;
  /** 用户解决干预的回调，传入 decision 和可选的 decision_note */
  onResolveIntervention?: (interventionId: string, decision: string, note?: string) => void;
  /** 流式生成中断信息 */
  interruption?: GenerationInterruption | null;
  /** 正文是否正在流式加载 */
  isManuscriptStreaming?: boolean;
};
```

注意：`onOpenSettings` 在新设计中不再使用。

---

## 9. 空状态

### 9.1 无小说时

当 `currentNovelId` 为 `null` 时，Editor 页面不渲染 SeriesWorkbench，而是显示引导卡片:

```tsx
<div className="flex flex-col items-center justify-center gap-6 py-20">
  <BookOpenText className="h-16 w-16 text-muted-foreground" />
  <h2 className="text-xl font-semibold">开始你的第一部小说</h2>
  <p className="text-muted-foreground max-w-md text-center">
    创建小说后，AI Agent 团队将协助你完成世界观设定、章节大纲、正文写作和审稿返修。
  </p>
  <button onClick={() => setIsCreatingNovel(true)}>
    创建小说
  </button>
</div>
```

### 9.2 有小说但无章节时

当有小说但没有章节数据时，SeriesWorkbench 正常渲染，但聊天面板显示初始引导消息，正文面板显示 "暂无章节内容"。

---

## 10. Demo Seed 体验

运行 `cargo run -p novelforge-cli -- demo-seed` 后:

1. 后端写入示例小说 `Ember Ascendant` 的 novels 元数据
2. 用户刷新浏览器
3. `AppShell.listNovels()` 查询 `/api/novels`，获取到 `Ember Ascendant`
4. 自动选中该小说 + 跳转到 `editor` 页面
5. Editor 加载该小说的章节列表、read model、大纲、世界观等数据
6. 群聊面板显示初始 Director 消息，正文面板显示示例章节内容

---

## 11. 关键验收场景

### 11.1 默认首屏

Given: 数据库中有至少一本小说，用户打开 `http://127.0.0.1:5173/`
Then:
- 首屏渲染 `SeriesWorkbench`（左右分屏工作台）
- 左侧可见 "群聊协作" 标题和消息列表
- 右侧 Tab 栏默认选中「正文」，显示小说正文内容
- 不出现 Dashboard 的 "NovelForge 工作台" 大标题

### 11.2 新建小说

Given: 用户点击新建小说，填写信息提交
Then:
- 页面切换到 Editor 页面
- Editor 渲染 SeriesWorkbench（空章节状态）
- 章节标题显示 "未命名章节"
- 不出现 "第七章：债炉" 或 "场景三" 等 demo 文案

### 11.3 已有 session 迁移

Given: 用户之前的 session 中 `currentPage` 为 `"dashboard"`
When: 打开前端
Then: 由于 persisted page 合法（`"dashboard"` 在 `isWorkbenchPage` 白名单中），不强制迁移到 `editor`

Given: 全新浏览器（无 session）
When: 打开前端
Then: 默认 `currentPage` 为 `"editor"`，进入 V2 工作台

### 11.4 开始连载（无干预）

Given: 用户打开编辑器，已有 8 章，大纲无冲突
When: 点击 `[开始连载]`
Then:
- 按钮变为「写入中...」，旁边出现 `[取消写作]` 按钮
- 进度指示器自动更新字数
- 写作完成后按钮恢复「开始连载」，取消按钮消失

### 11.4.1 开始连载（有干预）

Given: produceNextChapterPlan 返回 `pending_intervention`（如节奏分配）
When: 点击 `[开始连载]`
Then:
- 按钮变为「等待确认...」，干预卡片出现在群聊消息流中
- 卡片显示干预类型、描述、多个决策按钮
- 点击任一决策按钮 → 卡片显示已选择 → 自动进入写作阶段
- 若点击 `[取消写作]` → 干预卡片显示「写作已取消」→ 按钮恢复

### 11.5 取消写作

Given: 写作进行中（按钮显示「写入中...」）
When: 点击 `[取消写作]`
Then:
- 调用 `cancelJob(writeJobId)` 中止写作 job
- 按钮恢复为「开始连载」
- 若有干预卡片，显示「写作已取消」

### 11.6 AppShell 页面路由

Given: 当前页面为 `editor`
Then:
- `AppShell` 渲染顶部栏（Logo + 小说选择 + 开始连载/导出按钮）+ 进度指示器 + 分屏工作台
- 其他页面（dashboard、settings 等）不渲染进度指示器，「开始连载」按钮替换为对应页面操作

---

## 12. 不纳入本次改动的范围

- 后端 API 和数据模型（已在提交 `9134267` 完成，包含 V2 Team 连载生产系统）
- 后端多章自动编排 API（当前为逐章触发模式，每次点击「开始连载」写一章）
- WebSocket 实时通信逻辑
- Agent 实际行为和工作流
- Dashboard 页面的功能改动（保留但降级为次级页面）
- 移动端完整适配（仅保证基础可用）
- 暗色主题
- i18n 新增翻译 key
