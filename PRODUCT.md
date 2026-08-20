# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

主要用户是独立或小团队的长篇网文创作者。他们需要在连续数章乃至整部长篇的生产过程中管理设定、人物、剧情线、章节计划、正文、审稿和返修，而不是只生成一次性文本。

## Product Purpose

NovelForge 是独立小说 Agent 产品。它通过 Director、Writer、Auditor、Continuity 等 Agent 和可人工介入的工作流，把小说创建、档案采集、章节计划、写作、审稿、修订和定稿组织成可恢复、可追踪的持续生产流程。

成功意味着创作者无需依赖 Sheengo 服务，即可在本地完成小说生产闭环，并能在刷新、失败、重试和跨章节场景中恢复工作状态。

## Positioning

NovelForge 不是通用聊天写作框，而是以版本化工作台快照、领域事件、章节状态和人工决策为核心的长篇小说生产系统。

## Operating Context

- 本地或私有环境运行 Rust server、Vite 前端和 SQLite。
- 默认 Mock provider 可离线验证，真实 provider 通过 OpenAI-compatible 配置接入。
- 创作者主要在桌面端长时间操作，也需要在移动端查看和推进关键状态。
- 备份、恢复、导出和诊断是产品工作流的一部分。

## Capabilities and Constraints

- 最终技术栈固定为 Rust/Axum、SQLite、React/Vite/TypeScript。
- 运行时不依赖 Sheengo API、数据库、Redis、对象存储或认证 cookie。
- 不迁移、不兼容 Sheengo 旧小说或音乐项目数据。
- `novel-workbench/v1` 是 Rust 与 TypeScript 共享的版本化只读快照契约。
- 视频生成、音乐生成、图像生成不属于 NovelForge。
- 用户群聊输入的完整逐字消息流尚未独立持久化；领域事件派生的 Agent 消息和工作台状态可以恢复。

## Brand Commitments

- 产品名称固定为 NovelForge。
- 小说工作台的页面结构、中文文案、视觉 token、响应式行为和交互以 Sheengo commit `a7ff4645f4689d67c5242979f48b751abc3e1713` 及 `artifacts/browser-smoke-final-9/` 为冻结基线。
- 技术栈差异不构成用户可见差异的默认豁免。

## Evidence on Hand

- Sheengo 参考截图和浏览器状态：`/home/ao/project/sheengo/artifacts/browser-smoke-final-9/`。
- Sheengo 参考实现可通过 Git 历史读取，不恢复其生产路由。
- NovelForge 契约 fixture：`crates/novelforge-core/fixtures/novel-workbench-v1.json`。
- NovelForge Playwright 流程：`frontend/e2e/`。

## Product Principles

- 工作流状态必须清晰、可恢复，不依赖用户记忆。
- Agent 提供建议和执行能力，关键方向仍允许用户确认或介入。
- 长篇连续性、幂等和失败恢复优先于一次性生成速度。
- 用户可见行为以冻结基线为准，允许差异必须有证据和批准。
- 本地数据、密钥边界和可验证性优先。

## Accessibility & Inclusion

核心流程需要可访问名称、键盘操作、可见焦点、reduced motion 支持，并在桌面和 390px 移动视口保持可读、可操作且无横向溢出。
