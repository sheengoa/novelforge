# NovelForge 系统性排查与优化方案

> 排查日期：2026-08-26
> 排查范围：`main` 分支 `56f2c18`（工作区干净）
> 排查方法：静态代码审查（后端 44,763 行 Rust / 前端 React 源码 / 全部脚本与 CI 配置），按架构、性能、工程化、业务实现、安全、部署运维、依赖管理、文件结构八个维度分四路并行深查，关键高危结论经人工抽查源码二次核验。
> 评估基线：NovelForge 为**本地优先单用户产品**，安全类问题的严重程度均基于该威胁模型评定；同时标注了私有部署/多人化场景下的升级风险。
>
> 条目编号规则：`ARCH` 架构 / `PERF` 性能 / `ENG` 工程化 / `BIZ` 业务实现 / `SEC` 安全 / `OPS` 部署运维 / `DEP` 依赖管理 / `STRUCT` 文件结构。

---

## 目录

1. [执行摘要](#执行摘要)
2. [一、架构](#一架构)
3. [二、性能](#二性能)
4. [三、工程化](#三工程化)
5. [四、业务实现](#四业务实现)
6. [五、安全](#五安全)
7. [六、部署运维](#六部署运维)
8. [七、依赖管理](#七依赖管理)
9. [八、文件结构](#八文件结构)
10. [九、汇总问题清单与优先级路线图](#九汇总问题清单与优先级路线图)
11. [附录：当前做得好的方面](#附录当前做得好的方面)

---

## 执行摘要

### 总体评价

项目的事件溯源意图是认真的——聚合版本、幂等键、投影状态表、WS ticket 鉴权、备份 manifest 校验一应俱全；测试文化扎实（512 个 Rust 测试、26 个前端测试文件、16 个 e2e 场景）；CI 覆盖 fmt/clippy/test/e2e/cargo-audit/cargo-deny/npm-audit 并实测"生产拒绝默认 token"和备份恢复全链路，在同类项目中属于少见的扎实。

但执行层面存在三类系统性短板：

1. **核心读写路径背上了 O(事件总数) 的成本**：快照每请求全量重建 + 流式生成每 token 双写 SQLite + WS 每 client 100ms 轮询，三者叠加使长篇项目越写越慢；
2. **分层名存实亡**：业务编排大量沉淀在 10,956 行的 routes.rs，engine 的抽象收益归零，后台任务系统"入队即 spawn、重启即蒸发"，`write_series` 甚至无消费者；
3. **演示→产品的迁移未完成**：demo 数据泄漏进生产链路、Editor.tsx 单组件 69 个 useState、react-query 装而不用、群聊消息不可恢复。

另有一个必须立即修复的安全单点：未鉴权的 `/api/runtime-config.js` 直接下发 session token。

### 问题统计

| 维度 | 高 | 中 | 低 | 小计 |
|---|---|---|---|---|
| 架构 | 2 | 6 | 3 | 11 |
| 性能 | 5 | 6 | 3 | 14 |
| 工程化 | 1 | 5 | 2 | 8 |
| 业务实现 | 5 | 4 | 3 | 12 |
| 安全 | 1 | 2 | 4 | 7 |
| 部署运维 | 0 | 6 | 5 | 11 |
| 依赖管理 | 1 | 4 | 1 | 6 |
| 文件结构 | 1 | 3 | 4 | 8 |
| **合计** | **15** | **36** | **25** | **77** |

### 必须最优先处理的十件事

| # | 编号 | 一句话描述 |
|---|---|---|
| 1 | SEC-01 | 未鉴权端点直接下发 session token，鉴权模型被单点击穿 |
| 2 | BIZ-01 | `write_series` 任务入队后无任何消费者，连载写作永不推进 |
| 3 | PERF-02 | 流式生成每个 token 同步双写 SQLite，生成期间独占连接池 |
| 4 | BIZ-02/BIZ-03/BIZ-04 | 写下一章可重复提交且跨章串文 / 审稿确认可重交 / 切项目旧数据污染新视图 |
| 5 | OPS-01/OPS-02 | restore 不检查服务器在跑且不清 WAL；升级无版本门禁、无自动迁移前快照 |
| 6 | ARCH-02 | 后台任务重启即丢失，队列 worker 缺失 |
| 7 | PERF-01/PERF-03 | 快照每请求全量重建；WS 每 client 100ms 轮询打满 SQLite |
| 8 | SEC-02 | 提示词注入面：导入素材无隔离无上限，审稿结论直通发布门禁 |
| 9 | ENG-04 | 4 个脚本自测从未被执行入口，属虚假安全感 |
| 10 | STRUCT-01 | README 承诺的 docs/ 实际只有两张 PNG 入库，唯一架构审计文档存在丢失风险 |

---

## 一、架构

### ARCH-01【高】server 层直接编排 LLM 业务，越过 engine

- **位置**：`crates/novelforge-server/src/routes.rs:52-61`（import 全部 6 个 LLM Provider 具体类型）、`routes.rs:7957-7973`（Provider 工厂定义在 HTTP 层）、`routes.rs:438-547`（handler 内拼 prompt、调 provider、持久化消息）、`ws.rs:373-477`（WebSocket handler 内做返修排队/任务取消/事件记录）
- **问题**：Provider 选型构造、prompt 工程、Agent 编排本应属于 engine 的职责大量落在 routes.rs；server 同时依赖 store 与 llm 形成直连通道。"读 settings → 构造 provider → 调用"流程在 routes.rs 至少出现 5 处（492、6939、7417、7847、7911），mock 特判散落在调用点。
- **影响**：分层失效；编排逻辑无法被 CLI 或其他入口复用；修改一处需同步多处。
- **建议**：将 `build_provider_from_settings` 下沉到 novelforge-llm 作为 `ProviderFactory`；agent-chat/write 编排移入 engine；server 只保留 HTTP 解析与响应映射。可渐进实施：先收口工厂函数，再逐个搬迁 handler 内编排。

### ARCH-02【高】后台任务是"内存 spawn + DB 记账"，重启即丢失

- **位置**：`crates/novelforge-server/src/routes.rs:6891-6906`（generate_preview spawn）、`routes.rs:7343-7349`（repair spawn）、`crates/novelforge-server/src/app.rs:184-207`（watchdog 仅标记 interrupted）
- **问题**：`job_queue` 表有完整的 `queued/retry_queued/attempts` 状态机（store/job_queue.rs），但没有任何轮询 worker 从表里领取任务；执行全靠请求线程当场 spawn。进程重启后 running 任务标 failed，queued 任务永久滞留，retry_queued 无人认领；MAX_JOB_RETRIES=3 实际没有触发执行的路径。
- **影响**：任务丢失风险真实存在；长流程 LLM 作业对用户表现为"发起了但没下文"。
- **建议**：实现单 worker 循环：启动时扫描未完成任务重新入队，运行期以 `tokio::select!` + 通知（或退化为 500ms–1s 轮询 `status='queued'`）领取执行；watchdog 补上 queued 任务超时处理。

### ARCH-03【中】job_queue 状态机 TOCTOU 竞态，cancel_job 有死分支

- **位置**：`crates/novelforge-store/src/job_queue.rs:129-155`（先 SELECT 校验再 UPDATE，不在事务内）、`job_queue.rs:186-202`（if/else 两分支代码完全相同，注释声称的原子转换并未实现）
- **影响**：并发 cancel/complete 可能产生非法状态迁移；误导性注释说明实现已偏离设计意图。
- **建议**：改为 `UPDATE ... WHERE queue_job_id=? AND status=?` 条件更新并依据 rows_affected 判断，天然原子；删除死分支与失实注释。

### ARCH-04【中】事件派生快照靠非原子双写维持，事件流被全文膨胀

- **位置**：`crates/novelforge-store/src/world_bible.rs:47-79`、`chapters.rs:87-129` 等（先写业务行再 append 事件，两步无共享事务）；`chapters.rs:102-118`（每次保存章节把全文 content/draft 嵌入事件 payload）；`jobs.rs:509-543`（每条 workflow_events 再级联写一条域事件，payload 含原文）
- **影响**：第一步成功第二步失败时读到旧投影（虽可自愈但窗口期内数据不一致）；事件存储体积约为业务数据的 2~3 倍，而快照重建恰恰要全量加载这份膨胀流（见 PERF-01）。
- **建议**：行写入与事件 append 包进同一事务（EventStore.append 已支持传入 tx，改造点明确）；workflow_events 这类技术日志不再级联域事件；章节正文大字段在事件里只存 hash/摘要。

### ARCH-05【中】错误处理策略分裂：CoreError 形同虚设

- **位置**：`crates/novelforge-core/src/errors.rs`（仅 24 行 3 变体，使用点仅 2 处）；其余全部 `anyhow::Result` + 字符串消息。典型：`novelforge-engine/src/product_runtime.rs:39-41` 用 `anyhow::bail!(error.code())` 把错误码当消息抛出丢失上下文；`routes.rs:9744-9746` JSON 解析失败静默降级；routes.rs 中 `.ok()/unwrap_or_default()` 吞错约 116 处
- **影响**：API 错误码靠字符串约定维持；排障信息在层层传递中丢失。
- **建议**：定义覆盖 API 错误码族的 thiserror 枚举（Validation/NotFound/DraftConflict/ProviderUnavailable…）贯穿 store→engine→server；至少消灭 `bail!(code)` 式信息丢失写法。

### ARCH-06【中】novel-workbench/v1 契约薄弱：核心字段无类型、前后端纯手工同步

- **位置**：`crates/novelforge-core/src/contracts.rs:28-41`（`dossier: Value`、`context: Value`——大纲/世界书/角色等最重的数据是裸 JSON）、`contracts.rs:44-52`（版本校验为单字符串严格相等）；前端 `frontend/src/contracts/novelWorkbench.ts:1-80` 手抄 TS 类型 + 手写守卫，且版本校验只覆盖 workbench 快照两个入口（`api/client.ts:990,998`）
- **问题**：core 已依赖 schemars 且 models/events 都派生了 JsonSchema，唯独 contracts.rs 没有；无任何 codegen 脚本。
- **影响**：dossier/context 内部变更不会触发契约版本升级，前后端可能静默失配；手写 guard 与后端演进必然漂移。
- **建议**：为 WorkbenchSnapshot 及嵌套结构补 JsonSchema 派生，加 build 脚本产出 TS 类型供前端复用；dossier/context 至少定义 outline/world/characters 顶层形状；高频接口（chapters/review）补 parse 层。

### ARCH-07【中】demo 运行时泄漏进生产链路，双轨投影并存

- **位置**：`ws.rs:220-231`（任意 job 连接的首帧附带硬编码 demo 小说的 risk score，经 `load_or_rebuild_demo_read_model` → `engine/demo_runtime.rs:685-697`）；`demo_runtime.rs`（2011 行，engine 最大文件，混合演示种子数据与被 routes.rs 生产路径调用的持久化函数）；`product_runtime.rs:329-453` 与 demo 双轨实现投影，`READ_MODEL_PROJECTION` 常量定义两次
- **影响**：demo 数据进入生产 WS 协议；两套投影逻辑维护成本翻倍且行为可能漂移。
- **建议**：risk score 改为按 job 关联 novel 查询或移除；拆出 production 持久化路径，demo 种子数据 feature-gate 或移至 cli。

### ARCH-08【中】LLM Provider 抽象：工厂错位、重试样板五处复制、默认实现假流式

- **位置**：trait 设计合理（`llm/provider.rs:137-167` sink-based）；但重试循环在 `openai_compatible.rs:173-236`、`ollama_chat.rs:129`、`azure_openai_chat_completions.rs:137`、`gemini_generate_content.rs:126`、`anthropic_messages.rs:130` 五处近似复制；`openai_compatible.rs:196-205` stream_events 全量收集还 clone 一份；`provider.rs:147-159` 默认 `stream_complete_into` 一次性推全量 delta，team 主链路只用 `complete()`（`team/runner.rs:85`）
- **影响**：新增 provider 要抄 60 行重试样板；修一个重试 bug 改五处；主写作管线无逐 token 流式，前端 Primary 模式看不到打字效果。
- **建议**：抽取 `execute_with_retry` 泛型辅助统一五处；MockProvider 按句切分模拟真流式供前端联调；评估 team pipeline 接 sink。

### ARCH-09【低】WebSocket 广播丢帧客户端无感知

- **位置**：`ws.rs:249-252`（broadcast `recv()` 出错包括 Lagged 直接 continue）
- **影响**：客户端错过事件且不知道错过了。
- **建议**：Lagged 时向客户端发送 resync 提示帧，触发前端重新拉取快照。

### ARCH-10【低】server 体量失控：routes.rs 单文件 10,956 行，双前缀路由重复注册

- **位置**：`app.rs:350-533` 中 `/api/novel/v2/*` 与 `/api/v1/novel/v2/*` 两组注册指向同一批 handler（如 391-397 与 407-413 完全重复）
- **建议**：routes 按领域拆 module（chapters/review/settings/jobs…）；用数组循环合并重复前缀注册，消除手工双份维护。

### ARCH-11【低】代码规模分布失衡

- **现状**：core 1,789 行 / store 9,807 / llm 3,449 / engine 15,332（含 2011 行 demo_runtime）/ **server 20,178 行（routes.rs 占 10,956）** / cli 1,076
- **建议**：随 ARCH-01/ARCH-10 的搬迁自然瘦身 server；目标是将 routes.rs 控制在每领域一个千行以内模块。

---

## 二、性能

### 后端

#### PERF-01【高】workbench 快照每请求全量重建：9 路查询 + 事件流全量加载 + N+1

- **位置**：`routes.rs:9445-9480`（try_join! 9 路并发查询含 `event_store.load_all(novel_id)` 全量事件）、`routes.rs:9611-9614`（arc 循环内逐个查 beats）；导出更严重：`product_runtime.rs:545-561`（snapshots 逐章查）、`:707-726`（deviations 逐章查）、list_chapters 同一次导出调 3 次
- **影响**：百章项目每次打开工作台都要反序列化数万条事件并在内存 fold；前端轮询快照时成为持续负载。
- **建议**：beats/arcs 用一条 `WHERE arc_id IN (...)` 取回；messages/revision 从既有 `revision_hunks`/telemetry 表读取而非重放事件；以 `last_event_id` 为 key 做进程内快照缓存。

#### PERF-02【高】流式生成每 token 同步双写 SQLite

- **位置**：`routes.rs:7037-7056`（PreviewEventSink::push 对每个 TextDelta 执行一次 INSERT）→ `jobs.rs:217-227` → `jobs.rs:509-543`（SELECT MAX(version) + 事务 INSERT 级联域事件）
- **影响**：7000 字章节按 token 粒度可达数千次串行写 + 数千次额外事务；连接池仅 3（`app.rs:30`），生成期间基本独占写通道，其他 API 全部排在 busy_timeout 之后。
- **建议**：delta 批量缓冲（200ms 或 32KB 聚合落盘一次）；workflow_events 不再级联域事件；或 delta 只走内存广播、完成时落盘全文。

#### PERF-03【高】WS 每 client 100ms DB 轮询，首帧可能触发全量事件重放

- **位置**：`ws.rs:189-191, 248`（循环无条件查询 + 100ms sleep）；`ws.rs:221` 首帧 `load_or_rebuild_demo_read_model` 投影过期时 load_all 重放
- **影响**：10 个观察页 ≈ 100 QPS 空转查询打在单机 SQLite 上。
- **建议**：改通知模型（job runner 写库后主动推送，轮询作兜底）；空闲 job 指数退避至 2–5s。

#### PERF-04【中】幂等键检查在热路径全量扫描

- **位置**：`store/jobs.rs:332-364`（取回所有 completed 任务 payload 逐条 serde 解析比对），位于每次 write_chapter 必经路径（`demo_runtime.rs:327`）；`routes.rs:2725-2726` 用 json_extract 过滤无索引
- **建议**：jobs 表增加 `idempotency_key` 生成列 + 唯一索引（SQLite 支持 `GENERATED ALWAYS AS (json_extract(...)) VIRTUAL`），查询改等值匹配。

#### PERF-05【中】时间戳 TEXT 纳秒导致 CAST 扫描与排序语义脆弱

- **位置**：`store/job_queue.rs:228`（CAST 使索引无法范围过滤）；时间戳普遍以字符串纳秒写入（`jobs.rs:366-368`）；`jobs.rs:275-298` 游标按字符串比较，位数变化即破坏字典序
- **建议**：统一 INTEGER 存储纳秒（sqlx time feature 已引入），或至少定长零填充；watchdog 查询去掉 CAST。

#### PERF-06【中】读模型投影全量 JSON 重写 + 为取 last_event_id 全量 load_all

- **位置**：`store/projections.rs:11`（整个 CurrentReadModel 序列化为单行）；`product_runtime.rs:222-233`（拿最后一个 event_id 却 load_all 全部事件，而 `projections.rs:87-98` 明明已有 `ORDER BY sequence DESC LIMIT 1` 现成模式）
- **建议**：复用 LIMIT 1 查询；scenes/chapter_draft 拆列存储避免整模型重写。

#### PERF-07【低】连接池偏小、流式总超时偏紧

- **位置**：`store/db.rs:8-10`（默认 max_connections=1，server 显式 3）；`llm/openai_compatible.rs:18` DEFAULT_TIMEOUT_MS=30s 是**整个流式响应**的总超时（`:184`），本地慢速模型生成长章易超
- **建议**：pool 至少读写分离两个连接；流式超时拆为首字节超时 + chunk 间 idle 超时。

#### PERF-08【低】后台任务无 shutdown 信号、AbortHandle 插入竞口

- **位置**：`app.rs:178-230`（watchdog/WAL checkpoint 无 CancellationToken，graceful shutdown 不退出不 flush）；`routes.rs:6894-6906`（先 spawn 后 insert map，任务先完成则句柄残留）
- **建议**：CancellationToken 串联后台任务；insert 移到 spawn 之前。

### 前端

#### PERF-09【高】每个流式 token 重渲染整个工作台树

- **位置**：`app/App.tsx:83-84`（每帧 appendLiveGeneratedText）→ `stores/sessionStore.ts:305-324` → `pages/Editor.tsx:993` 订阅全文 → 以约 40 个 props 传给 SeriesWorkbench，回调全为内联箭头函数；SeriesWorkbench/AgentChatPanel/StreamingManuscriptPanel 均 未 memo
- **影响**：长章节生成时每秒数十次全树 reconciliation，低端机明显掉帧。
- **建议**：流式文本下沉到 StreamingManuscriptPanel 直连 store selector，Editor 不订阅全文；子组件 memo + useCallback 固定回调。

#### PERF-10【高】打字机动画 × 整段重解析双重放大

- **位置**：`components/StreamingManuscriptPanel.tsx:204-213`（24ms 每次 +1 字符）、`:218`（每帧 slice 全文）、`:83-165`（annotatedRender 每帧排序 annotations、重建 boundaries、全文切片）、`:79-81`（countWords 每帧 Array.from 全文）
- **影响**：2000 字 ≈ 2000 帧 × O(n) 切分，主线程持续满载；代码内自建的性能采集（`:261-278`）恰证明作者已知此处昂贵。
- **建议**：按 chunk 步进（每 tick 20–40 字符或 rAF 批量）；wordCount useMemo 且仅对已完成文本计算；标注结构仅在 annotations/highlight 变化时重建。

#### PERF-11【中】零代码分割，vite 无构建策略

- **位置**：`app/App.tsx:4-13`（10 页面静态 import，全仓无 React.lazy）；`vite.config.ts` 无 manualChunks
- **影响**：React 19 + zustand + react-query + lucide 全部打进单 bundle；Editor 拖带 WorldBibleEditor(1786 行) 等全部组件。
- **建议**：页面级 lazy() + Suspense（ErrorBoundary 已按页隔离，改造成本低）；vendor chunk 拆分。

#### PERF-12【中】聊天列表每渲染全量正则切分 + index key

- **位置**：`components/AgentChatPanel.tsx:119-136`（visibleMessages 过滤 + splitMessageBody 正则分段未 memo）、`:571`（key 掺 index）、MessageBubble 未 memo
- **影响**：与 PERF-09 叠加造成输入延迟；气泡失稳重挂载、动画丢失。
- **建议**：visibleMessages 提为 useMemo；key 用稳定 id；MessageBubble 包 memo。

#### PERF-13【中】Editor 初始化串行瀑布且吞错

- **位置**：`pages/Editor.tsx:1459-1473`——token→snapshot→context→agentFlow→details→characters→plotlines 七个请求顺序 await，后五个互相独立却串行，各自 `.catch(() => undefined)`
- **影响**：首屏时间为各 RTT 之和（慢 3–5 倍）；失败完全静默。
- **建议**：Promise.all 并行；失败集中到统一 banner 状态上报。

#### PERF-14【低】杂项渲染浪费

- **位置**：`components/CharacterRelationshipGraph.tsx:57-97`（edges 每渲染重算未 memo）；`app/AppShell.tsx:187-234`（novels effect 依赖 routePath，每次导航重拉）、`:273-288`（canvas resize 无节流）
- **建议**：edges useMemo；novels 仅在 novelId 失效时拉取；resize rAF 节流。

---

## 三、工程化

### ENG-01【高】CI 无 cargo 缓存，audit/deny 每次从源码编译

- **位置**：`.github/workflows/verify.yml:8-38`——npm 有缓存（:16-19）但 cargo 无任何缓存；`cargo install cargo-audit --locked` 与 `cargo install cargo-deny --locked`（:30,:33）每次源码编译各耗时数分钟；Playwright chromium 每次 `--with-deps` 重装（:27）
- **影响**：CI 时长膨胀至 15–30 分钟量级，拖慢所有反馈。
- **建议**：加 `Swatinem/rust-cache@v2`；audit/deny 改用 `taiki-e/install-action` 预编译二进制；缓存 `~/.cache/ms-playwright`。

### ENG-02【中】CI 触发与守护缺失：双触发、无 timeout、无 concurrency

- **位置**：`verify.yml:3-6` 与 release.yml——push 与 pull_request 均无 branches 过滤，PR 分支每次 push 跑两遍全量流水线；全仓无 timeout-minutes/concurrency
- **建议**：push 限定 main；加 `concurrency: { group, cancel-in-progress: true }`；job 加 30–45 分钟超时。

### ENG-03【中】验证链系统性重复执行

- **位置**：CI 直跑 dependency-check.sh（verify.yml:36），release-check.sh:11 又调它一次（cargo-deny 双跑）；verify.sh:14 与 security-check.sh:16 的 npm audit 完全相同命令双跑；verify.sh:15 全量 e2e 后 release-check.sh:12 → perf-check.sh:6 再跑三个 spec
- **影响**：同一 CI run 内重复计算；脚本职责边界模糊。
- **建议**：release-check.sh 只保留发布特有检查（README marker、backup/restore 演练、production token 拒绝），通用校验收敛到 verify.sh。

### ENG-04【高→按影响归入 P0】4 个脚本自测是孤儿，从未被执行

- **位置**：5 个 `*.test.sh` 中仅 check-manuscript-quality.test.sh 被 verify.sh:9 执行；dependency-check.test.sh、package-local-release.test.sh、start.test.sh、verify-real-provider.test.sh 无任何调用点（自测框架本身质量不错）
- **影响**：这四个脚本的回归只能人肉跑，表面有测试实则从未执行。
- **建议**：verify.sh 增加 `for t in scripts/*.test.sh; do bash "$t"; done` 统一 runner，或引入 bats。

### ENG-05【中】前端工具链空白：无 lint/format/typecheck script，覆盖率工具缺失

- **位置**：`frontend/package.json:6-11` 仅 dev/build/test/e2e 四个 script；typecheck 捆绑在 build（tsc --noEmit && vite build）；frontend/ 下不存在任何 eslint/prettier/biome 配置；@vitest/coverage-* 未安装、vite.config test 块无 coverage 配置
- **影响**：eslint-plugin-react-hooks 类检查完全缺失（Hooks 依赖数组 bug 无人拦截）；测试覆盖率不可度量。
- **建议**：新增 typecheck/lint/format 三个独立 script 并纳入 verify.sh；引入 Biome（一体化零配置起步）或 ESLint+Prettier；补 @vitest/coverage-v8。

### ENG-06【中】toolchain 浮动 stable，lint 策略无常量载体

- **位置**：`rust-toolchain.toml` channel="stable" 未固定具体版本；根目录无 rustfmt.toml/clippy.toml；workspace 与各 crate 均无 `[workspace.lints]`，clippy 严格度仅靠命令行 `-D warnings`
- **影响**：每次 stable 升级（约 6 周）都可能因新 lint 打红 CI；构建不可复现。
- **建议**：channel 固定具体版本号；lint 策略声明式写入 `[workspace.lints.rust] unsafe_code="deny"` 等。

### ENG-07【低】性能门禁用墙钟判断，不可靠

- **位置**：`scripts/perf-check.sh:5-12`（date +%s 差值 >120s 即失败）+ playwright workers=1 串行
- **影响**：CI 负载波动极易误报/漏报，无法定位哪个操作慢。
- **建议**：改为 performance.spec.ts 内对各关键交互做时长断言，废弃外层墙钟阈值。

### ENG-08【低】零散健壮性缺口

- **位置**：security-check.sh:18 依赖 rg 但不校验其存在；test-ten-chapter-generation.sh 仅 13 行固定参数包装；release.yml 打包前不跑任何测试
- **建议**：rg 缺失时报明确错误；ten-chapter 包装并入主脚本作 profile；release workflow build 前先 `cargo test --workspace`。

---

## 四、业务实现

### BIZ-01【高】write_series 任务入队后无任何消费者（功能缺陷）

- **位置**：`routes.rs:2791-2802` enqueue `"write_series"` 后直接返回，无 spawn；全仓库搜索确认没有任何代码匹配执行 `job_kind == "write_series"`；对比 revision_repair 入队后立即 tokio::spawn（`routes.rs:7337-7349`）；watchdog（`app.rs:193-207`）只处理 running 超时不管 queued
- **影响**：用户发起连续写作后任务永远停在 queued，UI 轮询一个永远不会变化的 job——README 宣称的「写下一章」闭环在此路径上是坏的。
- **建议**：为 write_series 补执行器，或随 ARCH-02 的队列 worker 一并解决。

### BIZ-02【高】「写下一章」无防重提交 + 完成态永不复位导致跨章串文

- **位置**：`pages/Editor.tsx:1939-1983`（handleProduceNextChapterPlan）、`:1871-1897`（handleRequestSerialStart）均无 pending/disabled 守卫；`stores/sessionStore.ts:294-304` 定义了 resetLiveGeneration 但**全仓无生产调用方**（已核验，仅测试引用）；`Editor.tsx:3099-3102` 正文取值 `liveGeneratedText || chapterPreviewText || draft`
- **影响**：(a) 快速双击对同一章排队两次规划/写作任务，消耗配额；(b) 生成完成后 liveGeneratedText 永久驻留，切到其他章节甚至其他项目，正文面板仍优先显示上一章内容，用户可能在旧文本上误操作返修。
- **建议**：提交类 handler 加 in-flight 标志；onSelectChapter/setCurrentNovel 时调用 `resetLiveGeneration(null)`。

### BIZ-03【高】审稿仲裁确认/误报标记可重复提交，确认后界面不刷新

- **位置**：`pages/Review.tsx:126-136`（handleQualityConfirmation 无 pending 态，catch 后不复原 loading）、按钮 `:237-250` 未 disabled；确认成功不 refetch qualityReport，fatal/important/suggestion 计数保持旧值
- **建议**：复用 Settings 页已有模式（`Settings.tsx:64,780-783` isSavingProvider 先例）：pending 禁用双按钮 + 提交中提示；成功后 refetch。

### BIZ-04【高】切项目时旧数据污染新视图（快照失败静默吞错）

- **位置**：`pages/Editor.tsx:1630-1632`（catch 注释"existing local workbench remains usable"，不清任何 state）；`:1651-1667` 仅 legacyWorkbenchReady=false 时清部分章节 state，agentMessages/decisionCards/dossier 不清
- **影响**：从项目 A 切到 B，若 B 快照接口失败（本地后端重启很常见），界面仍是 A 的聊天记录、决策卡、档案，且无任何提示——用户会把 A 的大纲当 B 的操作，这是最危险的数据错乱。
- **建议**：effect cleanup 清空全部镜像 state；catch 显式置 error 态并禁用交互。

### BIZ-05【高】WS chat.message 帧只发不收，实时通道消息在 UI 消失

- **位置**：发送侧 `pages/Editor.tsx:2926-2947` 成功后只 setActionMessage 不 setAgentMessages；接收侧 `app/App.tsx:82-119` 帧处理枚举中没有 "chat.message"，尽管解析层完整支持（`api/websocket.ts:290-311`）
- **影响**：走 WS 的 Director 回复/回执被静默丢弃；用户以为没发出去而重复发送。
- **建议**：App.tsx 补 chat.message 分支写入 agentMessages（按 id 去重）；WS 发送成功后乐观追加本地消息。

### BIZ-06【中】群聊记录恢复依赖快照，乐观消息 id 用 Date.now()

- **位置**：`pages/Editor.tsx:1482-1507`（仅快照成功时用 snapshot.messages 重建）、`:2321`（id: user-${Date.now()}）、`:2400-2409`（文本相等去重合并回执）
- **影响**：同毫秒 id 冲突；文本匹配去重可能误删相似消息；引导访谈等纯前端消息刷新即丢（与 README 自述限制一致，但 UI 未告知用户哪些消息不可恢复）。
- **建议**：id 改 crypto.randomUUID()；UI 标注"仅本次会话"的消息来源。

### BIZ-07【中】章节管理前端只剩 R/U，「发布快照」在前端缺位

- **位置**：`api/client.ts:1078-1138`（update 仅支持 length_target_min/max）；全仓无 create/delete chapter 入口；`pages/Publish.tsx:73-89` 仅 md/txt/json 导出无发布快照动作；chapter.published_at 字段存在但无 UI 引用
- **影响**：README.md:30 宣称的"章节 CRUD、发布快照"在前端只兑现查改与导出。
- **建议**：补齐新建/删除章节入口与发布快照操作（后端已有端点则接线；没有则在 README 如实降级描述）。

### BIZ-08【中】错误边界仅一层页面级，无恢复动作

- **位置**：`app/PageErrorBoundary.tsx:11-43`（仅 console.error + 静态文案，无重试按钮）；挂载点唯一 `app/App.tsx:190-192`
- **影响**：StreamingManuscriptPanel 标注渲染异常会打挂整个 Editor 包括聊天输入；局部崩溃放大为整页不可用。
- **建议**：在分屏两侧、WorldBible 地点图等高风险子树加内层边界并提供"重试该面板"。

### BIZ-09【低】表单校验薄弱，仪表盘存在硬编码假指标

- **位置**：创建小说对话框仅 HTML required（`app/AppShell.tsx:484-511`，标题无长度上限，而后端限 120 字符）；Dashboard.tsx:136 存在写死的 `{ minutes: 42 }` 假指标冒充真实数据
- **建议**：补 maxlength 对齐后端约束；假指标改 "--" 或接真实任务耗时。

### BIZ-10【低】自动保存存在跨场景竞态

- **位置**：`pages/Editor.tsx:1805-1839`——debounce 保存的 in-flight 响应无 active 检查，timeout 回调里直接 setState，场景已切换时 saved.revision 会写给新场景上下文
- **影响**：极端操作序列下 base_revision 错位，触发令用户困惑的 409 冲突。
- **建议**：保存回调校验 currentSceneId 是否仍匹配发起时的场景 id。

### BIZ-11【中】WebSocket 无重连无心跳，"reconnecting" 是幽灵状态

- **位置**：`api/websocket.ts:429-490`（connectJobEvents 仅连接一次）；对比 `stores/sessionStore.ts:16` 定义 reconnecting、`i18n.ts:103,541` 有重连文案、`app/App.tsx:144-147` onClose/onError 直接置 closed
- **影响**：服务重启或网络抖动后流式正文、agent 状态、介入通知全部静默失联，用户只看到"卡住"而非"断线"。
- **建议**：close 后指数退避重连（重取 ticket），状态写回 reconnecting 让 UI 可提示。

### BIZ-12【中】API 层类型安全靠 as 断言、无超时无取消

- **位置**：`api/client.ts` 全文件（如 :111 response.json() as Promise<...>）；所有 fetch 无 AbortSignal.timeout；`client.ts:883` token 兜底硬编码 "local-dev-token"；`openLegacyEvents`（:1035-1042）发起 SSE fetch 后丢弃响应体，是无效代码
- **建议**：统一封装 request<T>（超时 + 重试 + 响应守卫）；删除或真正实现 SSE 消费。

### BIZ-13【中】i18n 基建良好但新增 UI 大量绕过硬编码中文

- **位置**：`i18n.ts`（1058 行，强类型 key + en 回退，质量不错）；绕过者如 `AppShell.tsx:335`、`App.tsx:102`、`AgentChatPanel.tsx:300-372`、`StreamingManuscriptPanel.tsx:373,391`、`Editor.tsx` 多处
- **影响**：英文界面出现中文泄漏，翻译无法集中管理。
- **建议**：为组件文案补 key；加 lint 规则禁止 JSX 中文字面量。

---

## 五、安全

### SEC-01【高】未鉴权端点直接下发 session token，鉴权模型被单点击穿（已人工核验）

- **位置**：`crates/novelforge-server/src/app.rs:619-628`（该路由在 protected 之外，不受 require_session 保护）、`routes.rs:344-357`（处理器把 state.session_token 写入 JS body 返回 application/javascript）
- **攻击面**：任何能到达 127.0.0.1:3000 的请求无需凭证即拿到 token。恶意网页可通过 `<script src="http://127.0.0.1:3000/api/runtime-config.js">` 跨域脚本包含读取 globalThis 变量；服务端完全没有 Host 校验，DNS rebinding 可使攻击者页面变"同源"，进而携带 token 调用全部受保护 API。
- **影响**：用户浏览网页期间，私密创作内容可能被静默窃取或篡改；未来多人化此端点直接升级为横向越权入口。
- **建议**：① 将端点纳入会话保护，由前端带 token 的首次请求换取配置，或由 index.html 服务端模板注入；② 若必须免鉴权，校验 Host/Origin 只接受本机来源，阻断 DNS rebinding 与脚本包含；③ 增加 `X-Content-Type-Options: nosniff`。

### SEC-02【中】LLM 提示词注入面：素材无隔离直拼提示词，审稿结论直通发布门禁

- **位置**：`engine/team/prompts.rs:81-92`（draft.text 直接 format 进 Writer 上下文，无"数据非指令"边界声明）；`routes.rs:222-225`（LegacyImportRequest.content 只查非空无长度限制）；`team/pipelines/write_chapter.rs:211-216`（Director/Auditor 结论转 final_verdict 回写驱动门禁）
- **影响**：通过「导入素材」进入的第三方文本（他人设定、网文片段）可携带指令操纵 Writer/Auditor 输出，污染审稿结论影响发布判定；多人化后成内容投毒通道。
- **建议**：① 导入素材加长度上限；② 提示词对不可信文本用明确分隔符并声明数据边界；③ Auditor/Director JSON 结论在代码层强校验关键字段白名单后再落库。

### SEC-03【中】session token 比较非常量时间

- **位置**：`app.rs:662`（value == expected_token 普通比较）。日志只记 token_len 不记值（做得对）
- **影响**：回环地址上远程计时噪声大，单用户威胁模型下实际可利用性低；LAN/多人化后风险上升。
- **建议**：改 `subtle::ConstantTimeEq`；多人化时同步加认证失败限速。

### SEC-04【低】/api/v1/events/token 是静态假 token，安全剧场

- **位置**：`routes.rs:424-435`（无条件返回 sse_token: "novelforge-local-sse"，SSE 流也是静态桩）
- **建议**：删除该兼容端点，或复用 WS ticket 模式（一次性、TTL、绑定资源）。

### SEC-05【低】前端把 session token 永久存 localStorage，无过期无轮换

- **位置**：`frontend/src/api/client.ts:872-883`
- **建议**：token 仅存内存（runtime-config 注入已满足）；提供 CLI/设置页 token 轮换命令。

### SEC-06【低】密钥扫描扫不到 .env，模式覆盖窄

- **位置**：`scripts/security-check.sh:18-23`（rg 默认尊重 .gitignore，而 .env 恰是被 ignore 的）；模式不含 NOVELFORGE_SESSION_TOKEN 非默认值、sk- 前缀
- **建议**：扫描加 `--no-ignore --hidden`（排除 node_modules/target/dist）；扩充模式集。

### SEC-07【低】dotenvy 祖先链加载与 start.sh source 解析规则不一致

- **位置**：`app.rs:40-62`（exe 目录与 cwd 各自向上遍历找第一个 .env）；`start.sh:64-67`（bash source 解析）
- **影响**：深层目录运行可能意外加载仓库上层无关 .env；值含空格/#/引号时两种解析器结果不同，产生"CLI 正常、服务端异常"类疑难杂症；bash source 还会把 .env 当 shell 代码执行。
- **建议**：限定查找深度（exe 同级 + 包根两级）；启动脚本改逐行 grep/awk export 替代 source。

---

## 六、部署运维

### OPS-01【中】restore 直接拷贝覆盖在用数据库，不检测服务器运行、不清 WAL/SHM

- **位置**：`crates/novelforge-cli/src/main.rs:78-85`（fs::copy 后 connect 重建投影，全程无"目标库正被打开"检测，无删除 -wal/-shm 步骤）
- **问题**：生产库 WAL 模式运行（`store/db.rs:75-79`）。服务器仍在跑或残留 -wal 时，旧 WAL 可能被应用到新拷贝，轻则混杂重则页损坏。README 要求先 stop 但工具不强制。
- **建议**：restore 前检测目标 -wal 存在即拒绝；copy 后显式删除同目录 -wal/-shm；检测到 3000 端口健康应答则拒绝执行并提示。

### OPS-02【中】连接即迁移 + 无版本门禁，升级/回滚链路依赖人工纪律

- **位置**：`store/db.rs:24`（每次 connect 都跑 sqlx::migrate!，server 启动/doctor/restore 全部隐式触发）；16 个前向迁移无降级能力；RELEASE-MANIFEST 无 version 字段（`package-local-release.sh:96-109` 只有 commit_hash）；CLI 无 version 子命令
- **影响**：新二进制一启动就把库推到最新 schema，此时想回滚旧版二进制会因迁移记录不匹配报错，唯一出路是升级前备份——而备份是纯手工步骤。
- **建议**：① CLI 提供 version 子命令并内嵌编译期版本；② 启动迁移前若检测到将有新迁移应用，先自动 VACUUM INTO 快照到 `.novelforge/backups/pre-migrate-*`；③ manifest 补 version 字段。

### OPS-03【中】start.sh 前台挂终端关窗即死；无日志落地；超时提示承诺打印日志却什么都不打

- **位置**：`start.sh:136`（后台启动但 stdout/stderr 未重定向任何文件）、`:147`（trap EXIT 清理）、`:155`（wait 使脚本驻留前台）、`:123-124`（提示看日志后 return 1，什么都没打印）
- **影响**：关终端 SIGHUP 杀掉服务，与"一键启动"产品预期不符；排障只能盯 stdout；启动失败时无日志可看。
- **建议**：日志追加写 `.novelforge/logs/server.log`（按大小轮转）；setsid/nohup 脱离终端或明确文档化"保持窗口开启"；wait_for_health 失败时 tail 最后 N 行日志。

### OPS-04【中】端口占用无前置检测，失败表现是傻等 30 秒

- **位置**：`start.sh:115-125`（health 轮询 30×0.5s）；`start-windows.ps1:73-80`（60 次 Invoke-WebRequest 重试）；两脚本都不预检端口
- **建议**：启动前探测端口：已有 /api/health 应答则提示"已在运行"，其他服务占用则立即报错退出。

### OPS-05【中】doctor 能力过薄且有两处硬编码失真

- **位置**：`novelforge-cli/src/main.rs:357-382`（只查 DATABASE_URL/连接/demo 投影）；`:395` 输出恒为字面量 "provider: mock"，与实际配置无关；`:130-137` restore preflight 的 migrations 恒填 "ok"，真实校验失败信息还被吞掉替换成笼统文案（`:173-175`）
- **影响**：配了 openai_compatible 但忘设 key 时 doctor 给出错误结论；恢复演练报告可信度打折。
- **建议**：doctor 补充 provider 配置与 env 存在性（复用 provider_health）、schema 版本、WAL 大小、最近备份时间戳；provider 行动态输出；preflight 如实报告迁移结果。

### OPS-06【中】Windows 停止路径全是强杀，无优雅停机

- **位置**：`start-windows.ps1:62`（Stop-Process -Force）、`:84-87`（finally 中 CloseMainWindow 5 秒不成即 Force）；对照 Linux 侧 start.sh:94-101 有 TERM→等待→KILL 阶梯
- **建议**：Windows 先 taskkill /pid X（不带 /f）优雅终止，Force 作最后手段。

### OPS-07【低】pid 文件无进程身份校验

- **位置**：`start.sh:92-103`（读 pid 直接 kill，不核对进程名；pid 内容损坏会让 kill 在 set -e 下失败）；`start-windows.ps1:59-63` 同样
- **建议**：kill 前核对 `/proc/$pid/comm` 包含 novelforge-server；pid 数值化校验。

### OPS-08【低】打包脚本 rm -rf 目标受未验证环境变量控制，验证可用开关跳过

- **位置**：`package-local-release.sh:13-14`（NOVELFORGE_RELEASE_NAME 无合法性校验）+ `:23`（rm -rf "${release_dir}"）；`:4-6` SKIP 开关可完全跳过发布前验证
- **建议**：release_name 白名单 `[A-Za-z0-9._-]`；SKIP 需显式原因并在 manifest 记录。

### OPS-09【低】发布完整性校验小瑕疵

- **位置**：`package-local-release.sh:89-91`（find|sort|xargs sha256sum 对空格文件名脆弱，CI 版 release.yml 已改 while read 更稳，两实现不一致）；`:36`（notes 恒为最近 20 条提交与 tag 区间无关）
- **建议**：本地脚本照抄 CI 的 `while IFS= read -r` 实现；notes 基于 `git describe --tags --abbrev=0)..HEAD`。

### OPS-10【低】可观测性：仅 stdout 日志、无指标端点

- **位置**：`main.rs:14-19`（EnvFilter 合理）；/api/health（routes.rs:340-342）与 /api/ready（:359-421，含 DB/provider 分项）不错；但无 /metrics，LLM 统计只在 diagnostics JSON
- **建议**：短期把 /api/diagnostics/export 纳入 doctor 输出；长期预留 Prometheus 文本端点（多人化前置条件）。

### OPS-11【低】CI 缺 shellcheck

- **位置**：verify.yml 无 shellcheck 步骤，因此 OPS-07~09 这类脚本问题只能靠人眼
- **建议**：verify.yml 加 shellcheck（start.sh + scripts/*.sh）。

---

## 七、依赖管理

### DEP-01【高】Web 核心栈落后一个 major，锁文件存在重复版本

- **位置**：`Cargo.toml:20,24,29,32`——axum 锁 0.7.9（最新 0.8.x）、thiserror "1"（lock 同时存在 1.0.69 与传递带入的 **2.0.18** 双版本）、tower-http 0.5（lock 同样 0.5.2 + 0.6.11 双份）、schemars 0.8（最新 1.x）。sqlx 0.8/reqwest 0.12/time 0.3 属主流无需动；锁文件无 yanked 条目
- **影响**：双版本徒增编译时间与体积；axum 0.7 收不到新特性与后续修复。
- **建议**：先做两组"去重式"升级——thiserror 1→2（宏 API 兼容近乎零破坏）、tower-http 0.5→0.6；axum 0.8 迁移集中在 server crate 三个文件（主要是路由参数 {param} 语法变化），现有 16 个 e2e 场景可兜底回归。

### DEP-02【中】tower 未纳入 workspace.dependencies

- **位置**：`crates/novelforge-server/Cargo.toml` dependencies 与 dev-dependencies 各写一遍 tower = "0.5"（features 不同），是六个 crate 中唯一不走 workspace 管理的外部依赖
- **建议**：提升到 workspace.dependencies 统一版本与 features。

### DEP-03【中】repository 元数据是占位符

- **位置**：`Cargo.toml:15` `https://example.invalid/novelforge`，实际远端为 GitHub（git remote -v 证实）
- **影响**：发包/SBOM/审计工具读取时误导。
- **建议**：改为真实仓库地址。

### DEP-04【中】cargo-deny multiple-versions=warn 使 20 组重复依赖永不失败

- **位置**：`deny.toml:19-21`；Cargo.lock 中 getrandom×3、rand 0.8/0.9、hashbrown×2 及 DEP-01 所列各组
- **建议**：升为 "deny" 后用 skip/skip-tree 白名单已知豁免，逐版本收敛。

### DEP-05【中】前端依赖新旧混杂，策略不一致，缺 engines

- **位置**：`frontend/package.json`——偏旧：zustand 4.5.7（5.x stable 且 React 19 兼容更好）、tailwindcss 3.4.19（v4 已 GA）、tailwind-merge 2.6.1、lucide-react 0.468.0；最新：vite 8/vitest 4/plugin-react 6；React 19.2.8 精确钉死与其余 ^ 策略不一致；无 engines 字段（node 22 仅 CI 隐式约定）
- **建议**：zustand→5 与 tailwind→4 可择期单独 PR；补 `"engines": {"node": ">=22"}`；钉死策略统一。

### DEP-06【低】advisory 豁免散落命令行，npm audit 硬门禁阻塞发布链

- **位置**：RUSTSEC-2023-0071 豁免以 --ignore 参数写在 security-check.sh:9-14 而非 deny.toml [advisories].ignore；npm audit --audit-level=moderate 作为每 run 硬门禁，第三方传递依赖出新 advisory 会直接阻塞整条发布链
- **建议**：豁免统一收敛 deny.toml；npm audit 改 weekly 定时报告而非每 run 门禁。

---

## 八、文件结构

### STRUCT-01【高】README 承诺的 docs/ 实际只有两张 PNG 入库，唯一审计文档存在丢失风险

- **位置**：README.md:240 称"详细的架构说明、API 文档、发布清单见 docs/"，但 `git ls-files docs` 仅返回两张 PNG；磁盘上的 docs/development/novelforge-v2-audit.md（33KB）与 docs/superpowers/plans/（87KB mockup 等 3 文件）全部未入库；`.gitignore` 用 `/docs/*` + 逐文件白名单机制（白名单精确到两个具体 PNG 文件名，**新增截图会被静默忽略**）；文档内容停留在 7 月上旬，代码活跃开发到 8 月下旬
- **影响**：贡献者 clone 得到的 docs/ 近乎为空，README 承诺落空；唯一的架构审计文档只在一台机器上。
- **建议**：development/superpowers 脱敏入库或删除 README 该句；.gitignore 改目录级白名单（`!/docs/screenshots/**`）而非逐文件枚举。（注：本优化文档同样受此 ignore 规则影响，入库前需调整 .gitignore）

### STRUCT-02【中】AGENTS.md / CLAUDE.md 被 gitignore，协作约定不分发

- **位置**：`.gitignore:23-24` 显式忽略两者（CLAUDE.md 是指向 AGENTS.md 的本地 symlink）；AGENTS.md 承载提交规范、需求确认流程等项目协作约定
- **影响**：新协作者/新 agent 实例 clone 后拿不到任何项目约定。
- **建议**：约定应当共享则去掉 ignore 入库；刻意私有则移出仓库，避免"看似公共实为私有"。

### STRUCT-03【中】crate 组织粒度不一致

- **位置**：cli 是单个 1076 行 main.rs 承载全部子命令；store/lib.rs 达 554 行，除 22 个 pub mod 外塞入大型测试模块 phase_2_schema_tests（lib.rs:28 起）；对比 core/engine/llm 的 lib.rs 均只做声明导出（9/15/62 行）
- **建议**：cli 按子命令拆 commands/ 模块；store 将 lib.rs 内联测试迁至对应模块。

### STRUCT-04【中】两个已合并的 feature 分支残留

- **位置**：feature/phase-1a-web-workbench 与 feature/v2-backend-remediation 经 `git branch --merged main` 验证均已完整并入 main
- **建议**：直接 `git branch -d` 删除。

### STRUCT-05【低】output/ 不在 .gitignore

- **位置**：根目录 output/（空的 playwright 输出目录）未被 ignore 匹配，一旦产生文件即成 untracked 噪音甚至误提交。对比 .novelforge* 系列、target/、dist/、test-results 均已正确忽略
- **建议**：.gitignore 补一行 `/output/`。

### STRUCT-06【低】Projects.tsx 与 Publish.tsx 是仅有的两个零测试页面

- **位置**：frontend/src/pages/ 下其余 8 个页面均有同名 .test.tsx
- **建议**：补齐同等粒度渲染测试，或注明豁免原因。

### STRUCT-07【低】.impeccable 规格引用来源不可追溯

- **位置**：`.impeccable/surfaces/frontend-src-pages-editor-tsx.md`（唯一入库的设计权威规格）正文引用的 Sheengo commit a7ff4645 与 artifacts/browser-smoke-final-9/ 均不存在于本仓库，疑似前代项目遗留
- **建议**：补充来源说明并归档至 docs/design，或随 V2 设计定稿后重写。

### STRUCT-08【低】README 截图未压缩

- **位置**：docs/screenshots/ 两张无损 PNG 共约 1MB
- **建议**：pngquant 转 WebP 或压缩 PNG（通常减 60-70%），保持文件名不变。

---

## 九、汇总问题清单与优先级路线图

### P0 —— 正确性与安全（建议立即处理）

| 编号 | 问题 | 类型 |
|---|---|---|
| SEC-01 | runtime-config.js 未鉴权下发 token + Host 校验缺失 | 安全 |
| BIZ-01 | write_series 无消费者，连载写作不推进 | 功能缺陷 |
| PERF-02 | 流式生成每 token 双写 SQLite | 性能/稳定性 |
| BIZ-02 | 写下一章防重提交缺失 + liveGeneratedText 跨章串文 | 业务正确性 |
| BIZ-03 | 审稿确认/误报标记可重复提交 | 业务正确性 |
| BIZ-04 | 切项目旧数据污染新视图 | 业务正确性 |
| OPS-01 | restore 覆盖在用数据库不清 WAL | 数据安全 |
| OPS-02 | 迁移无门禁、无自动迁移前快照、无版本标识 | 数据安全 |
| ARCH-03 | job_queue TOCTOU 竞态 | 正确性 |
| ENG-04 | 4 个脚本自测无执行入口 | 工程化 |

P0 验收标准：write_series 端到端走通并有 e2e 场景覆盖；runtime-config 在无 Host 校验时拒绝外部来源；restore 在服务器运行时拒绝执行；防重提交有单测；脚本自测全部纳入 verify.sh。

### P1 —— 性能与健壮性（1–2 个迭代）

| 编号 | 问题 | 类型 |
|---|---|---|
| ARCH-02 | 后台任务队列 worker 缺失、重启丢失 | 架构 |
| PERF-01 | 快照每请求全量重建 + N+1 | 性能 |
| PERF-03 | WS 每 client 100ms 轮询 | 性能 |
| PERF-09/10 | 前端流式全树重渲染 + 打字机双重放大 | 性能 |
| BIZ-05/BIZ-11 | WS chat.message 只发不收 + 无重连 | 业务健壮性 |
| SEC-02 | 提示词注入面治理 | 安全 |
| OPS-03/04 | 日志落地 + 端口预检 | 运维 |
| OPS-05 | doctor 动态化、消除硬编码失真 | 运维 |
| BIZ-07 | 章节新建/删除与发布快照接线（或如实降级 README） | 业务完整性 |
| PERF-04 | 幂等键生成列 + 索引 | 性能 |

P1 验收标准：十章连续生成全程 WS 断线可自动恢复；快照接口在百章项目上 P95 < 200ms（本地基准）；perf spec 内交互时长断言替代外层墙钟。

### P2 —— 可维护性与工程化（择期渐进）

| 编号 | 问题 | 类型 |
|---|---|---|
| ARCH-01/ARCH-10 | Provider 工厂下沉、routes.rs 按领域拆分 | 架构 |
| ARCH-06 | 契约 JsonSchema + TS codegen | 架构 |
| ARCH-04 | 双写事务化、事件 payload 瘦身 | 架构 |
| ARCH-05 | 错误码枚举贯穿三层 | 架构 |
| ARCH-07/ARCH-08 | demo 链路拆除、重试样板统一 | 架构 |
| A-前端 | Editor.tsx 拆分（69 useState）、接入 react-query 或移除死依赖、契约 parse 层推广 | 前端架构 |
| PERF-11 | 路由懒加载 + vendor chunk | 性能 |
| ENG-01/02/03 | CI 缓存、触发收敛、验证链去重 | 工程化 |
| ENG-05/06 | 前端 lint/typecheck/coverage、toolchain 固定 | 工程化 |
| DEP-01~06 | thiserror/tower-http 去重 → axum 0.8；tower 收口；engines；deny 收紧 | 依赖 |
| STRUCT-01~08 | docs 入库与 .gitignore 白名单化、协作约定分发、分支清理等 | 结构 |

P2 验收标准：routes.rs 拆分后单模块 ≤1500 行；契约类型由 codegen 生成；CI 时长降至 ≤8 分钟；cargo-deny multiple-versions=deny 通过。

### 实施原则

1. **不需要推翻现有 schema**：P0/P1 全部可在现有表结构与契约版本上渐进完成；
2. **先正确性后性能最后可维护性**：BIZ/SEC/OPS 类问题直接影响用户数据与信任，优先于一切重构；
3. **重构伴随测试**：ARCH 类改动以现有 512 个 Rust 测试 + 16 个 e2e 场景为回归底线，涉及行为变化的先补测试再动代码。

---

## 附录：当前做得好的方面

排查中发现以下实现质量较高，优化过程中应保持而非破坏：

- **SQL 注入防护**：store 层全程 sqlx 参数化，无用户输入进入 SQL 文本；
- **SSRF 防护**：provider base_url 对 loopback/私网/link-local/云元数据地址拦截，有 override 开关与测试覆盖（`llm/config.rs:60-95`）；
- **密钥治理**：API Key 全程只在环境变量，providers 表只存变量名；备份不含密钥值有专项测试；.env 不入库不出包；首启随机 256-bit token 且 chmod 600；生产拒绝默认 token 有代码与 CI 双重把关；
- **WS ticket 鉴权设计**：一次性、30s TTL、绑定 job_id（`ws.rs:133-158, 548-559`，含测试）；
- **在线备份一致性**：VACUUM INTO 事务一致快照 + integrity_check + manifest schema_version 严格校验（拒绝更高版本）；
- **输入校验常量齐全**：标题 120 字符、草稿 200KB、payload 64KB 在 handler 层生效；axum Json 提取器自带 2MB 上限；
- **韧性基础**：启动清理中断作业 + watchdog + 周期 WAL checkpoint；
- **测试文化**：512 个 Rust 测试、26 个前端测试文件、16 个 e2e 场景、脚本自带手写自测框架（虽部分未接线，框架本身质量好）；
- **CI 发布流水线**：四平台矩阵、checksum、release-check 实测生产拒绝默认 token 与备份恢复全链路；
- **i18n 基建**：强类型 key、插值、en 回退（问题在于绕过使用，而非基建本身）。
