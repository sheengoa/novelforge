# NovelForge 全面优化执行计划（2026-09）

> **执行状态（2026-09-15 收尾）：Batch 5–11 全部完成并提交。** 全量基线：Rust 594 测试全绿、前端 279 测试全绿、tsc/build/lint 零错误、cargo-deny 通过、verify 脚本自测全过。全覆盖代码审查（前后端）发现的 2 项 P1 与全部 P2 已修复；视觉验证 14/14 张截图（7 页面 × 桌面/移动）全部通过。
> **明确遗留（记录为后续项）**：① 提交式写章命令多步落库未事务化（审查 P2，幂等重放极端场景报错）；② LLM 重试 jitter 为确定性抖动（P3，抗惊群效果弱）；③ 演示种子数据为英文内容（属 mock 数据非 UI，本地化会破坏大量测试断言，暂缓）；④ 审查报告 P3 级杂项（annotate 读改写原子性、PRAGMA 作用域、i18n 少量漏网、字数口径等）见提交 `64795b9`/`bb1f1a3` 对应审查记录。

> 基准：`main` @ `cd84bf7`，工作区含 4 个未提交的前端文件（Batch 4）。
> 依据：`docs/optimization-plan.md`（2026-08-26，77 项审计）逐项复核 + 本轮前后端深度再分析（后端 NEW-B-*、前端 NEW-F-* 共 20 项新发现）。
> 本文档是后续执行的**唯一主计划**，取代 `docs/execution-progress.md` 的"后续步骤"部分；条目详情（代码位置、影响分析）以审计文档为准，本文只列结论与任务。

---

## 一、执行摘要

上一轮审计的 P0 清单十件事中，**7 项已由 Batch 0–3 提交兑现**（SEC-01、ARCH-03、BIZ-01、ARCH-02 主体、ENG-04、OPS-02 主体、OPS-01 一半），Batch 4（前端 BIZ-02/03/04/05）代码已写但**未验证、未提交，且存在 3 个提交阻塞问题**——当前 `npm run build` 是红的（缺 i18n key，tsc 编译失败）。

本轮复核结论：

1. **上一轮修复引入了 2 个新的高危问题**：`revision_repair` 任务存在"请求方 spawn + 队列 worker"双执行竞态（同一返修可能被执行两次，内容二次替换）；worker 循环无 panic 隔离（一次任务 panic 会让整个队列永久停摆）。
2. **Batch 4 未提交改动本身引入 1 个回归**：`setCurrentNovel` 无条件重置流式生成状态，而它在同一项目内会被重复调用（路由导航、切语言），流式生成中途触发即**丢失整章正文**。
3. **P1/P2 审计条目基本未动**：PERF 全部 14 项、ARCH 大部、SEC 6 项、OPS 9 项、ENG 5 项仍在。
4. 基线健康度：Rust 528 测试全绿；前端 229 测试中 6 个失败（遗留断言过时，需分诊）；tsc 1 错（未提交改动所致）。

后续分 **7 个批次（Batch 5–11）**执行，先收尾未提交改动与正确性，再攻性能，最后做架构与工程化。预计规模：**L×2 + M×4 + S×1**（批次级）。

---

## 二、现状盘点

### 2.1 审计条目状态总览（77 项）

| 状态 | 条目 |
|---|---|
| 已修复（已提交） | SEC-01、ARCH-03、BIZ-01、ENG-04、ARCH-02*、OPS-02*、OPS-01*、ARCH-01*（*=部分修复，剩余见批次任务） |
| 已修复（未提交，Batch 4） | BIZ-03（完整）、BIZ-02/BIZ-04（大部分）、BIZ-05（接收侧） |
| 未修复 | PERF 全部 14 项；ARCH-04~11 及 ARCH-01/02 剩余；SEC-02~07；OPS-03~11 及 OPS-01/02/05 剩余；ENG-01~03/05~08；DEP-01~06；BIZ-06~13；STRUCT-01*~08（STRUCT-01 的 docs 入库已由 `0a1db29` 完成） |

### 2.2 工作区未提交改动（Batch 4）的提交阻塞项

| # | 问题 | 位置 | 说明 |
|---|---|---|---|
| M1 | 缺 i18n key，`npm run build` 红灯 | `Editor.tsx:1645`、`i18n.ts` | `editor.workbenchSnapshotUnavailable` 不在 TranslationKey 联合类型中，tsc 直接报错；运行时返回 `undefined` 使错误 banner 静默消失 |
| M2 | `setCurrentNovel` 重置逻辑引入流式正文丢失回归 | `sessionStore.ts:278-294` | AppShell 在每次 novel 路由导航、Editor 在切语言时都会以相同 id 重调它 → 流式生成中途触发即清空 `liveGeneratedText`，完成摘要报"字数：0" |
| M3 | `/revise` 走 WS 时用户消息重复两条 | `Editor.tsx:2369-2377` 与 `:2995-3005` | 入口无条件追加 + WS 分支再追加 |

次级问题（不阻塞提交，随 Batch 5 一并修）：`incomingChatMessage` 只写不清（重挂后幽灵消息、跨项目串聊）；切项目成功路径不清 `currentTaskId`（WS 仍连旧书 job）；`command ? \`${text}\` : text` 冗余、role 大小写不一致。

### 2.3 测试基线（2026-09-07 实测）

| 项 | 结果 |
|---|---|
| `cargo test --workspace` | **528 全部通过**（10 个 target） |
| `npx tsc --noEmit` | **1 个错误**（M1 所致，未提交改动引入） |
| `npm test -- --run` | **6 个失败 / 223 通过**（26 个文件中 4 个文件失败） |

失败测试名单（需在 Batch 5 分诊：断言过时则更新断言，真实回归则修代码）：

- `src/api/client.test.ts` ×2（creation readiness 的冻结顺序 / 基础设施告警过滤）
- `src/app/App.test.tsx` ×2（独立角色变更详情页 / 总纲分支详情页渲染，各 ~1s 超时）
- `src/app/language-toggle.test.tsx` ×1（中英文切换样例文案）
- `src/pages/Editor.test.tsx` ×1（空状态文案 "请先创建或选择一部小说。"）

### 2.4 规模数据（对照审计基线）

- Rust 源码 52,628 行（+17.6%）；`routes.rs` 10,976 行（不降反增）；`app.rs` 8,102 行（最大增长点：新增 worker/watchdog）；`Editor.tsx` 3,326 行 / 36 useState；`client.ts` 1,817 行。
- 测试：Rust 528（+16）；前端 26 个测试文件 / 229 用例；e2e 4 个 spec。

---

## 三、本轮新发现问题清单（20 项）

### 后端（NEW-B-*）

| 编号 | 严重度 | 位置 | 一句话描述 |
|---|---|---|---|
| NEW-B-01 | **高** | `routes.rs:7369-7384` × `app.rs:226-241` | revision_repair 入队后 spawn 直接执行，worker 1s 内也会 claim 同一任务（状态机允许 Running→Running）→ 同一返修并发执行两次，后完成方失败触发 retry → 内容被二次替换 |
| NEW-B-02 | **高** | `app.rs:229-241` | worker 在循环内直接 await 任务，任务 panic 会终结整个 worker task，队列永久停摆至进程重启 |
| NEW-B-03 | 中 | `app.rs:185-189`、`job_queue.rs:264-286` | claim 与执行之间崩溃 → 重启后仅标 failed("interrupted") 不自动重排，与代码注释"自动恢复"不符 |
| NEW-B-04 | 中 | `job_queue.rs:250-262`、`job_runner.rs:194-205` | 重试上限按 attempts 行数计（每轮失败写 2 行）→ 实际最多执行 2 次而非 MAX_JOB_RETRIES=3 |
| NEW-B-05 | 中 | `routes.rs:6843-6872` | POST /api/jobs 接受任意 job_kind，worker 只消费 3 种白名单 → 其它 kind 永久 queued 无反馈 |
| NEW-B-06 | 中 | `job_queue.rs:414-428` | claim 置 running 后，load/事件记录失败会使 claim 整体报 Err，任务无人执行，只能等 5min watchdog 兜底 |
| NEW-B-07 | 中 | `cli/main.rs:106-143` | restore 写锁探测探不到空闲运行的 server（WAL 模式不持锁）→ fs::copy 仍可覆盖在用库；缺 /api/health 健康检测 |
| NEW-B-08 | 低 | `job_runner.rs:44-126` | write_series 无 job 级超时，10 章串行可占住唯一 worker 5–10 分钟 |
| NEW-B-09 | 低 | `job_runner.rs:207-211` | 失败详情截断 80 字符塞进 progress_step 字段，语义混用，排障信息丢失 |
| NEW-B-10 | 低 | `cli/main.rs:212-236`、`db.rs:32-68` | 备份校验对临时副本触发真实迁移并产生临时 pre-migrate 快照垃圾 |
| NEW-B-11 | 低 | `job_runner.rs:105-113` | write_series 进度分母含"将跳过"章节，多数完成时 percent 长期停滞失真 |
| NEW-B-12 | 低 | `Editor.tsx:1932,1949` | 前端提交 write_series 后无任何 job 轮询，UI 永远停在 queued；后端契约已就绪，闭环缺最后一环 |

### 前端（NEW-F-*）

| 编号 | 严重度 | 位置 | 一句话描述 |
|---|---|---|---|
| NEW-F-1 | 高 | `Editor.tsx:1645` | 即 M1（i18n key 缺失，编译红 + 错误提示静默失效） |
| NEW-F-2 | 高 | `sessionStore.ts:282-293` | 即 M2（setCurrentNovel 需加同 id 短路守卫） |
| NEW-F-3 | 中 | `App.tsx:87`、`sessionStore.ts:331`、`Editor.tsx:3193` | `stream.token` 帧丢弃 `chapter_id`；切章 `resetLiveGeneration(null)` 反而打开 jobId 守卫 → 旧任务 token 继续累积进新章节视图 |
| NEW-F-4 | 中 | `sessionStore.ts:466`、`Editor.tsx:1667-1687` | incomingChatMessage 消费后不清空：重挂重放幽灵消息、跨项目串聊；该链路零测试 |
| NEW-F-5 | 中 | `Editor.tsx:2369/:2995` | 即 M3（用户消息双条） |
| NEW-F-6 | 低 | `sessionStore.ts` | 切项目不清 agentStatuses / revisionHunks（慢性膨胀）/ currentJobStep / incomingChatMessage |
| NEW-F-7 | 低 | `Editor.tsx:1681` 等 | role 大小写混用、`command ? \`${text}\` : text` 冗余、"system" 角色实际渲染无区分 |
| NEW-F-8 | 低 | `websocket.ts:429-490` | WS ticket 请求失败后无恢复路径，CONNECTING 期间 sendFrame 返回 false 静默走 HTTP fallback（与 BIZ-11 一并处理） |

---

## 四、执行计划（Batch 5–11）

> 编号延续 `execution-progress.md`。每批完成即提交并跑该批验证；批内提交按"提交拆分"粒度。原则：**先正确性 → 后性能 → 最后可维护性**；重构以 528 个 Rust 测试 + e2e 为回归底线。

### Batch 5 — Batch 4 收尾 + 本轮回归修复（最优先，规模 S）

**目标**：把工作区未提交的 BIZ-02/03/04/05 修干净、恢复绿的构建，落地提交。

| # | 任务 | 来源 |
|---|---|---|
| 1 | `i18n.ts` 补 `editor.workbenchSnapshotUnavailable`（en/zh 两条） | M1 / NEW-F-1 |
| 2 | `setCurrentNovel` 首行加 `state.currentNovelId === currentNovelId` 短路守卫 | M2 / NEW-F-2 |
| 3 | 删除 `Editor.tsx:2995-3005` 的重复用户消息追加块 | M3 / NEW-F-5 |
| 4 | `incomingChatMessage` 消费即置 null；`setCurrentNovel` 时清空；补 App.test 分支断言 | NEW-F-4 |
| 5 | 快照成功路径 `setCurrentTaskId(null)` 释放旧 WS 连接 | NEW-F-6 部分 |
| 6 | 顺手清理：模板串冗余、role 大小写统一 | NEW-F-7 |
| 7 | `stream.token` 透传 `chapter_id` 并在写入前过滤当前章节 | NEW-F-3 |
| 8 | 6 个失败 Vitest 分诊修复（readiness 断言 2、App 详情页 2、language-toggle 1、Editor 空状态 1） | §2.3 |
| 9 | 补关键单测：serialStartPending 防重、快照失败清理、setCurrentNovel 同 id 守卫 | 防回归 |

**验证**：`tsc --noEmit` 0 错；`npm test` 全绿（229/229）；`cargo test --workspace` 保持全绿；构建产物 `npm run build` 成功。
**提交拆分**：`修复：前端写入流程防重、状态清理与聊天消息同步`（可按 BIZ 拆 2–3 个）。

### Batch 6 — 后端任务队列正确性加固（规模 M）

**目标**：消除双执行竞态与队列停摆风险，补齐 BIZ-01 用户体验闭环。

| # | 任务 | 来源 |
|---|---|---|
| 1 | 删除 `routes.rs:7375-7384` 的 spawn，revision_repair 统一交 worker 消费；或 spawn 前先原子 claim，失败即放弃 | NEW-B-01 |
| 2 | 每个 job 用独立 `tokio::spawn` 执行 + `JoinError(is_panic)` 捕获按失败处理，worker 主循环加 supervisor | NEW-B-02 |
| 3 | 启动时对 interrupted 任务自动 `retry_job`（或修正失实注释） | NEW-B-03 |
| 4 | 重试计数改为只含真实执行 attempt | NEW-B-04 |
| 5 | `create_queue_job` 校验 job_kind 白名单，非法 kind 400 | NEW-B-05 |
| 6 | claim 后事件记录失败不丢任务（返回 job 事后补偿，或回滚状态） | NEW-B-06 |
| 7 | restore 增加"/api/health 有应答即拒绝"预检；copy 前二次探测收窄 TOCTOU 窗口 | NEW-B-07 / OPS-01 剩余 |
| 8 | write_series job 级 deadline；错误详情移出 progress_step；进度分母改待生成章节数 | NEW-B-08/09/11 |
| 9 | 备份校验连接提供跳过 pre-migrate 快照的开关 | NEW-B-10 |
| 10 | **前端**：write_series 提交后轮询 job 状态直至终态，驱动 UI 推进 | NEW-B-12 |
| 11 | worker/watchdog 补 CancellationToken（优雅停机 flush） | ARCH-02 剩余 / PERF-08 |

**验证**：新增回归测试（双执行防护、panic 隔离、白名单 400、重试次数）；`cargo test --workspace` 全绿；`scripts/test-ten-chapter-generation.sh` 走通；e2e workbench spec 通过。
**提交拆分**：`修复：消除 revision_repair 双执行竞态`、`修复：worker panic 隔离与重试语义修正`、`修复：restore 空闲检测与任务恢复闭环`、`功能：write_series 前端任务轮询闭环`。

### Batch 7 — 后端性能（P1，规模 L）

**目标**：拆掉"越写越慢"的三座大山，达成快照 P95 < 200ms（百章本地基准）。

| # | 任务 | 来源 |
|---|---|---|
| 1 | 流式 delta 缓冲聚合落盘（200ms / 32KB 阈值）；workflow_events 不再级联域事件 | PERF-02 |
| 2 | WS 轮询改通知模型（job runner 写库后主动推送）+ 空闲指数退避至 2–5s | PERF-03 |
| 3 | 快照重建：beats/arcs 批量 IN 查询；导出路径 N+1 消除；last_event_id 复用 `ORDER BY sequence DESC LIMIT 1` | PERF-01 / PERF-06 |
| 4 | jobs 表幂等键生成列 + 唯一索引，查询改等值匹配 | PERF-04 |
| 5 | 时间戳统一 INTEGER 纳秒（新写入），watchdog 去 CAST | PERF-05 |
| 6 | 连接池读写分离扩容（≥2 写 + 读池）；流式超时拆首字节 + idle | PERF-07 |
| 7 | 配套：快照接口基准脚本（ perf spec 内交互时长断言替代外层墙钟） | ENG-07 |

**验证**：`cargo test --workspace` 全绿（含事件重放等价性测试）；e2e 全量；本地百章快照基准 P95 < 200ms；`perf-check.sh` 通过。
**提交拆分**：每个 PERF 条目独立提交（`性能：…`）。

### Batch 8 — 前端性能与实时健壮性（P1，规模 M）

**目标**：长章流式生成不掉帧；WS 断线自动恢复。

| # | 任务 | 来源 |
|---|---|---|
| 1 | 流式文本 selector 下沉至 StreamingManuscriptPanel，Editor 不订阅全文；SeriesWorkbench/AgentChatPanel/StreamingManuscriptPanel 加 memo，回调 useCallback | PERF-09 |
| 2 | 打字机按 chunk 步进（20–40 字符/tick 或 rAF 批量）；wordCount useMemo 仅对完成文本计算；annotatedRender 结构缓存 | PERF-10 |
| 3 | 聊天列表 visibleMessages useMemo、稳定 key、MessageBubble memo | PERF-12 |
| 4 | Editor 初始化七请求并行化（Promise.all）+ 失败统一 banner | PERF-13 |
| 5 | WS 指数退避重连（重取 ticket）+ 心跳 + reconnecting 状态点亮 UI；ticket 失败恢复路径 | BIZ-11 / NEW-F-8 |
| 6 | `request<T>` 统一封装（超时 + 响应守卫）；删除 openLegacyEvents 死代码与 "local-dev-token" 兜底 | BIZ-12 |
| 7 | 消息 id 全部改 `crypto.randomUUID()` | BIZ-06 / NEW-F-7 |
| 8 | edges useMemo、resize rAF 节流 | PERF-14 |

**验证**：vitest 全绿；e2e 全量；手工冒烟：2000 字流式生成时 Performance 面板无长帧（>100ms）；杀掉后端重启，WS 自动重连并恢复流式。
**提交拆分**：`性能：…`×3、`修复：WebSocket 断线重连…`、`重构：API 客户端统一封装`。

### Batch 9 — 架构治理（P2，规模 L）

**目标**：恢复分层，routes.rs 瘦身至每领域 ≤1500 行；契约由 codegen 生成。

| # | 任务 | 来源 |
|---|---|---|
| 1 | routes.rs 按领域拆 module（chapters/review/settings/jobs/workbench…）；双前缀重复注册用数组循环合并 | ARCH-10 / ARCH-11 |
| 2 | agent-chat / write 编排从 handler 移入 engine；server 只留 HTTP 解析与响应映射 | ARCH-01 剩余 |
| 3 | 业务行写入与事件 append 包进同一事务；章节正文事件 payload 只存 hash/摘要 | ARCH-04 |
| 4 | thiserror 错误枚举（Validation/NotFound/DraftConflict/ProviderUnavailable…）贯穿 store→engine→server；消灭 `bail!(code)` | ARCH-05 |
| 5 | WorkbenchSnapshot 补 JsonSchema 派生 + build 脚本产出 TS 类型；dossier/context 顶层定形 | ARCH-06 |
| 6 | demo 泄漏拆除：ws.rs 首帧 risk score 按 job 关联 novel 查询；product/demo 双轨投影合并；demo 种子收敛至 cli `demo-seed` | ARCH-07 |
| 7 | 五处 provider 重试样板抽 `execute_with_retry`；MockProvider 按句模拟真流式 | ARCH-08 |
| 8 | WS Lagged 发送 resync 提示帧，前端重新拉快照 | ARCH-09 |

**验证**：行为不变的硬指标——`cargo test --workspace` 全绿、e2e 全量通过、`novel-workbench/v1` 契约版本不变；routes.rs 拆分后单模块 ≤1500 行。
**提交拆分**：每个 ARCH 条目独立提交（`重构：…`），拆分与搬迁分步走。

### Batch 10 — 工程化、依赖与安全（P2，规模 M）

**目标**：CI ≤8 分钟；lint/格式/覆盖率有门禁；依赖去重与已知安全项收口。

| # | 任务 | 来源 |
|---|---|---|
| 1 | CI：rust-cache + 预编译 audit/deny + Playwright 缓存；push 限 main、concurrency、timeout | ENG-01/02 |
| 2 | 验证链去重：release-check 只留发布特有检查；npm audit 移出每 run 门禁 | ENG-03 / DEP-06 |
| 3 | 前端补 `typecheck`/`lint`/`format` script + Biome；`@vitest/coverage-v8`，纳入 verify.sh | ENG-05 |
| 4 | rust-toolchain 固定版本 + `[workspace.lints]` 声明式 lint | ENG-06 |
| 5 | 依赖：thiserror 1→2、tower-http 0.5→0.6（去重）；tower 入 workspace；repository 修正；deny multiple-versions 收紧；前端补 engines | DEP-01 部分/02/03/04/05 部分 |
| 6 | axum 0.7→0.8 迁移（独立 PR，e2e 兜底） | DEP-01 剩余 |
| 7 | 安全：导入素材长度上限 + 提示词数据边界声明 + 结论字段白名单校验；token 常量时间比较；删除静态 sse_token 端点；token 移出 localStorage；密钥扫描强化；.env 加载规则统一 | SEC-02/03/04/05/06/07 |
| 8 | 运维：start.sh 日志落地 + 端口预检 + pid 身份校验；doctor 动态化消除硬编码；Windows 优雅停机；打包脚本加固；shellcheck 入 CI | OPS-03~09/11 |
| 9 | verify.sh 补 shellcheck / 脚本健壮性 | ENG-08 |

**验证**：`./scripts/verify.sh` 全绿；CI 时长 ≤8min；`cargo deny check` 通过；security-check 扫描强化后无新增误报。
**提交拆分**：`工程：…`×n、`安全：…`×n、`依赖：…`。

### Batch 11 — 前端业务完整性与收尾（P2，规模 M）

**目标**：README 承诺与 UI 兑现对齐；杂项清零。

| # | 任务 | 来源 |
|---|---|---|
| 1 | 章节 UI 补全：接线已有 `POST /chapters`（新建）与 `POST /chapters/:id/publish`（发布快照）；删除端点缺失——按决策项 D1 定（补后端删除 or UI 不提供删除） | BIZ-07 |
| 2 | react-query 去留按决策项 D2 执行 | 审计遗留 |
| 3 | 内层错误边界（分屏两侧、WorldBible 图）+ 重试按钮 | BIZ-08 |
| 4 | 表单 maxlength 对齐后端约束；Dashboard 假指标改真实数据或 "--" | BIZ-09 |
| 5 | 自动保存竞态：回调校验 currentSceneId | BIZ-10 |
| 6 | i18n 硬编码中文清理（AppShell/AgentChatPanel/StreamingManuscriptPanel/Editor 残留）；lint 规则禁止 JSX 中文字面量 | BIZ-13 |
| 7 | 路由级 React.lazy + vendor chunk 拆分 | PERF-11 |
| 8 | Projects/Publish 补渲染测试 | STRUCT-06 |
| 9 | AGENTS.md 入库与否按决策项 D4；.impeccable 规格归档说明；README 截图压缩 | STRUCT-02/07/08 |
| 10 | 更新 `docs/optimization-plan.md` 各条目状态标注，归档本计划执行结果 | 文档收尾 |

**验证**：vitest + e2e 全绿；典型桌面端与移动端视口人工检查（对照设计验收）；README 与实际功能一致性走查。

---

## 五、决策项（2026-09-07 已由用户授权执行者按建议落定）

| # | 决策 | 结论 |
|---|---|---|
| D1 | BIZ-07 章节删除 | **补后端 `DELETE /chapters/:id`**（硬删除，含事件与投影清理），前端接线新建/发布/删除 |
| D2 | react-query 去留 | **移除依赖**；数据请求统一走 Batch 8 的 `request<T>` 封装 |
| D3 | 依赖升级节奏 | **axum 0.8 纳入本轮**；tailwind 4 / zustand 5 缓行为独立 PR，不在本轮 |
| D4 | AGENTS.md 入库 | **入库共享**（CLAUDE.md symlink 保持本地不入库） |

## 六、总验收标准

1. `./scripts/verify.sh` 全绿（fmt + clippy + 528+ Rust 测试 + 前端 229+ 测试 + 全部 e2e + 脚本自测）；
2. `npm run build`（含 tsc）与 `cargo build` 零错误零警告；
3. 性能：百章项目快照 P95 < 200ms；2000 字流式生成无 >100ms 长帧；10 个观察页打开时 SQLite 无空转峰值；
4. 韧性：任务 panic 不停摆、进程重启任务自动恢复、WS 断线 5s 内自动重连并恢复流式；
5. 审计文档 77 项 + 新发现 20 项全部标记状态（fixed / wontfix 附理由），无悬空项。

## 七、实施原则与风险

- **手术式修改**：每批只动该批清单内的内容；重构与行为变更不同提交。
- **先补测试后动刀**（Batch 9 架构搬迁尤其如此），以现有测试 + e2e 为回归底线。
- **未提交的 Batch 4 是别人的在制品**：Batch 5 只在其上修复并提交，不推倒重做。
- **风险点**：Batch 7 的 WS 通知模型改造涉及实时链路协议，需保留轮询兜底开关一个批次，观察后再删；Batch 9 的 routes 拆分纯移动代码，靠"拆分前先冻结行为测试"控险。
- **回退**：每批独立提交、独立可回退；数据库相关改动（PERF-04/05）新增迁移沿用既有 pre-migrate 快照兜底。
