---
version: 1
slug: "frontend-src-pages-editor-tsx"
primary_target: "frontend/src/pages/Editor.tsx"
related_targets: ["frontend/src/app/AppShell.tsx","frontend/src/components/SeriesWorkbench.tsx"]
---

## 来源说明（2026-09-07 补充）

- 本文件引用的 Sheengo commit `a7ff4645f4689d67c5242979f48b751abc3e1713` 与 `artifacts/browser-smoke-final-9/` 均为前代项目遗留产物，未随当前仓库分发，仅作历史设计背景参考。
- 当前实现以本仓库代码为准：结构、视觉与交互的权威来源是 `frontend/src/` 现有代码与 `docs/` 现有文档；两者与上述遗留引用冲突时，一律以仓库代码为准。

## Scope And Mode

- 范围：NovelForge 全局应用壳、Editor、世界观和剧情线的小说生产工作台表面。
- 模式：Operate。

## Audience And Job

- 长篇网文创作者在一个持续会话中确认档案、推进章节、观察 Agent 状态、审稿和返修。
- 核心操作是与 Director 对话并通过决策推进；右侧工作区负责核对结果和上下文。

## Content And Constraints

- Sheengo commit `a7ff4645f4689d67c5242979f48b751abc3e1713` 和 `artifacts/browser-smoke-final-9/` 是结构与视觉权威。
- 保留 NovelForge 现有 Rust API、WebSocket、工作台契约、状态管理和可访问名称。
- 产品品牌改为 NovelForge；不恢复 Sheengo 登录、月光、音乐、漫画或电商能力。
- 桌面和 390px 移动视口均不得横向溢出。

## Direction

- 近黑平台壳、冷白文字、低对比描边和克制表面层次。
- 桌面使用固定侧栏、项目进度头和可拖拽 40/60 双栏；移动端采用顶部横向导航与上下堆叠工作区。
- 第一屏应立即呈现小说阶段、Director 协作和当前工作区，不以任务指标卡开场。

## Unresolved

- 用户群聊完整逐字历史尚未独立持久化，视觉复刻不能消除该后端差异。
