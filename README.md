# NovelForge


NovelForge 是一个本地优先的长篇网文创作工作台。项目通过 Rust 后端、SQLite 事件存储、可路由的 LLM Provider、后台任务队列以及 React 工作台，支撑从新建小说、章节生成、审稿、风险拦截、修复到导出和备份的闭环流程。

当前项目已达到 Phase 3 的本地生产 Beta 基线。它仍然是本地单机产品形态，不是托管式多租户 SaaS；默认不依赖 PostgreSQL；Provider 密钥不落库、不进入备份产物。

## 当前状态

Phase 3 生产 Beta 能力已实现：

- 真实 Provider 端到端验收夹具，覆盖新建小说、生成章节、审稿、修复和导出。
- Writer、Auditor、Reviewer Agent 的 Provider 路由。
- Provider 遥测：token、延迟、重试次数、错误类型、模型路由、trace id、延迟桶、失败分类和 token 成本汇总。
- 审稿质量报告：解释说明、误报处理和人工确认动作。
- Provider 配置错误、缺失 API key 环境变量、模型返回非 JSON、网络超时、保存冲突、备份/恢复失败等恢复界面。
- 基于 API key 环境变量名的 Provider 配置，并在备份中进行脱敏。
- 后台任务队列：进度、取消、重试和失败恢复。
- 迁移兼容性、备份 manifest 兼容性、损坏备份拒绝恢复、并发写入边界测试。
- 生产级 Settings、Editor、Export、Backup、Diagnostics、Operation History 界面。
- 本地 docs 中记录了 Phase 3 发布检查清单和验收报告。

Phase 4 代码审查修复已完成。当前进入生产就绪硬化阶段，重点是让验证门禁可重复、补齐依赖审计入口、校准本地生产 Beta 与完整生产标准之间的差异。

## 仓库结构

```text
.
├── crates/
│   ├── novelforge-core      # 领域模型、ID、事件、API DTO、错误类型
│   ├── novelforge-store     # SQLite 迁移、事件存储、设置、遥测、任务记录
│   ├── novelforge-llm       # Mock Provider 与 OpenAI-Compatible Provider 抽象
│   ├── novelforge-engine    # 工作流、Agent 运行时、质量报告、后台任务
│   ├── novelforge-server    # Axum HTTP/WebSocket API
│   └── novelforge-cli       # doctor、demo seed/reset、backup、restore
├── frontend/                # React/Vite/Tailwind 工作台与前端测试
├── scripts/
│   ├── verify.sh            # 本地确定性验证入口
│   ├── release-check.sh     # 生产发布门禁
│   ├── package-local-release.sh
│   └── verify-real-provider.sh
├── docs/                    # 本地规划、设计、发布文档，当前有意被 git 忽略
├── .env.example             # 本地环境变量模板
├── Cargo.toml               # Rust workspace
└── README.md
```

## 技术架构

NovelForge 按职责拆分，而不是按页面或单个功能堆叠。

### 后端

- `novelforge-core`：维护稳定契约，包括 ID、领域模型、事件、请求/响应 DTO 和核心错误。
- `novelforge-store`：负责 SQLite 持久化，包括迁移、事件存储约束、Provider 设置和路由、草稿修订、遥测、操作历史、任务队列记录。
- `novelforge-llm`：负责 LLM Provider 抽象，包含确定性的 Mock Provider 和 OpenAI-Compatible Provider。
- `novelforge-engine`：承载产品行为，包括 demo/product runtime、写作工作流、auditor/arbiter、风险映射、质量报告、Provider 路由 Agent 调用和后台任务。
- `novelforge-server`：通过 Axum 暴露本地 HTTP/WebSocket API，并使用 session token 保护接口。
- `novelforge-cli`：提供本地运维命令，包括 doctor、demo seed/reset、backup 和 restore。

### 前端

前端是 React 18 + Vite 应用，使用 Zustand 管理本地会话和编辑状态，Tailwind CSS 管理样式，Vitest 做组件测试，Playwright 做浏览器端到端测试。

主要界面：

- Dashboard：当前小说、风险状态、故事状态和主操作入口。
- Editor：章节草稿编辑、自动保存、提交、冲突恢复、超时和非 JSON 恢复提示。
- Review：审稿结论、审计证据、质量报告、误报标记和人工确认。
- PlotLines：故事线和 read-model 视图。
- Settings：Provider 设置、诊断、操作历史、导出、备份和恢复指引。

## 环境要求

- Rust toolchain，版本以 `rust-toolchain.toml` 为准。
- Node.js 和 npm。
- SQLx 可用的 SQLite 环境。
- 如需运行 e2e 测试，需要安装 Playwright 浏览器依赖。

安装前端依赖：

```bash
cd frontend
npm install
cd ..
```

首次运行 Playwright 前安装浏览器：

```bash
cd frontend
npx playwright install
cd ..
```

## 环境变量

初始化本地环境文件：

```bash
cp .env.example .env
```

常用变量：

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite
NOVELFORGE_BIND_ADDR=127.0.0.1:3000
NOVELFORGE_ENV=development
NOVELFORGE_SESSION_TOKEN=local-dev-token
NOVELFORGE_PROVIDER_KIND=mock
OPENAI_COMPATIBLE_BASE_URL=https://api.openai.com/v1
OPENAI_COMPATIBLE_API_KEY=
OPENAI_COMPATIBLE_MODEL=gpt-4.1-mini
```

工作台请求使用 `x-novelforge-session` 请求头。本地开发时，前端默认使用 `local-dev-token`。生产模式下必须显式设置 `NOVELFORGE_ENV=production`，并把 `NOVELFORGE_SESSION_TOKEN` 改成非默认值。

Provider API key 必须保存在环境变量里。数据库保存的是环境变量名，不保存密钥值。备份产物只写入脱敏配置，不能包含真实 Provider 密钥。

## 本地运行

启动后端：

```bash
cargo run -p novelforge-server
```

默认监听地址为：

```text
127.0.0.1:3000
```

如需切到生产配置边界，至少设置：

```bash
NOVELFORGE_ENV=production
NOVELFORGE_BIND_ADDR=127.0.0.1:3000
NOVELFORGE_SESSION_TOKEN=<replace-with-random-secret>
cargo run -p novelforge-server
```

另开一个终端启动前端：

```bash
cd frontend
npm run dev
```

打开 Vite 输出的本地地址即可访问工作台。后端默认数据库地址为：

```text
sqlite:.novelforge/novelforge.sqlite
```

写入 demo 数据：

```bash
cargo run -p novelforge-cli -- demo-seed
```

重置 demo 数据：

```bash
cargo run -p novelforge-cli -- reset-demo
```

运行本地健康检查：

```bash
cargo run -p novelforge-cli -- doctor
```

## 核心流程

### 新建与写作

1. 打开工作台。
2. 使用 `New novel` 创建小说。
3. 进入 `Editor`。
4. 编辑章节草稿。
5. 提交章节。
6. 查看任务状态、风险提示和审稿结果。

### 审稿与修复

1. 进入 `Review`。
2. 查看最终 verdict、fatal finding 数量、质量解释、证据引用和建议动作。
3. 需要时进行人工确认或标记误报。
4. 使用 `Repair in editor` 回到编辑器修复草稿。
5. 再次提交修复后的草稿。

### Provider 设置

1. 进入 `Settings`。
2. 配置 Provider kind、base URL、model、API key 环境变量名，以及是否允许本地 URL。
3. 保存 Provider 设置。
4. 运行 Provider health check。
5. 查看 Diagnostics 和 Operation History。

## 验证

运行本地确定性验证：

```bash
./scripts/verify.sh
```

该脚本会执行：

- `cargo fmt --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- CLI backup/restore 重点测试
- 前端 TypeScript build
- 前端 Vitest
- 前端 Playwright e2e

默认 Playwright 验证不运行真实 Provider 用例，因为它需要外部凭据。

运行生产发布门禁：

```bash
./scripts/release-check.sh
```

发布门禁会执行完整本地验证、Rust advisory audit、前端 npm audit、SQLite 备份/恢复/doctor 兼容烟测，并确认 `NOVELFORGE_ENV=production` 时默认 `local-dev-token` 会被拒绝。该脚本要求本机已安装 `cargo-audit`：

```bash
cargo install cargo-audit --locked
```

当前发布门禁对 `RUSTSEC-2023-0071` 做显式 audit 例外：该 advisory 来自 SQLx lockfile 中的可选 MySQL 依赖 `rsa`，而 NovelForge 的 SQLx 配置为 `default-features=false` 且只启用 `sqlite`。可以用 `cargo tree -p novelforge-store` 确认当前构建图只包含 `sqlx-core` 和 `sqlx-sqlite`。

构建本地生产发布包：

```bash
./scripts/package-local-release.sh
```

发布包会生成到 `.novelforge-release/<timestamp>/`，包含 `novelforge-server`、`novelforge-cli`、README、`.env.example` 和 `frontend/dist` 静态资源。

## 真实 Provider 验收

真实 Provider 验收是显式开启的流程，用于验证 OpenAI-Compatible Provider 的完整链路：创建小说、配置 Provider、Provider 生成章节、审稿、回到编辑器修复、导出。

需要设置：

```bash
NOVELFORGE_REAL_PROVIDER_E2E=1
NOVELFORGE_REAL_PROVIDER_BASE_URL=<openai-compatible-base-url>
NOVELFORGE_REAL_PROVIDER_MODEL=<model-id>
NOVELFORGE_REAL_PROVIDER_API_KEY=<secret>
```

运行：

```bash
./scripts/verify-real-provider.sh
```

不要提交 Provider API key。不要把真实 key 写入文档、测试、截图或备份产物。

## 生产发布清单

发布前必须确认：

- 必需环境变量已设置：`NOVELFORGE_ENV=production`、`NOVELFORGE_SESSION_TOKEN=<非默认随机值>`、`NOVELFORGE_DATABASE_URL=sqlite:<生产数据库路径>`、`NOVELFORGE_BIND_ADDR=<监听地址>`。
- 如使用真实 Provider，Provider key 只存在于环境变量中，数据库只保存 key 的环境变量名。
- 升级前先备份：

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
  cargo run -p novelforge-cli -- backup:.novelforge/backups/pre-upgrade
```

- 在临时数据库上演练恢复和 doctor：

```bash
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  cargo run -p novelforge-cli -- restore:.novelforge/backups/pre-upgrade
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  cargo run -p novelforge-cli -- doctor
```

- 运行生产发布门禁：

```bash
./scripts/release-check.sh
```

- 真实 Provider 发布验收按需运行：

```bash
./scripts/verify-real-provider.sh
```

### Production Start Command

启动生产服务：

```bash
NOVELFORGE_ENV=production \
NOVELFORGE_SESSION_TOKEN=<replace-with-random-secret> \
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
NOVELFORGE_BIND_ADDR=127.0.0.1:3000 \
cargo run -p novelforge-server
```

### Rollback Procedure

如果升级后发布门禁、`doctor` 或工作台验证失败，按以下流程回滚：

1. 停止当前 NovelForge server。
2. 恢复上一个二进制或解压上一个本地发布包。
3. 使用最后一次已验证备份恢复数据库：

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
  cargo run -p novelforge-cli -- restore:.novelforge/backups/pre-upgrade
```

4. 对恢复后的数据库运行 `doctor`：

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
  cargo run -p novelforge-cli -- doctor
```

5. 使用升级前的 `.env` 和原 `NOVELFORGE_SESSION_TOKEN` 启动旧版本 server。

### Known Local-First Limitations

已知本地优先限制：

- 当前是单用户本地生产形态，不是多租户 SaaS。
- SQLite 适合单机本地使用，不提供跨机器高可用。
- Session token 是本地边界保护，不替代公网身份系统；不要直接暴露到不可信网络。
- Provider 调用受外部服务稳定性、模型输出质量和网络状态影响，发布前应运行真实 Provider 验收。
- `docs/` 是本地忽略目录，不作为发布包内的权威文档来源。

## CLI 操作

### Doctor

```bash
cargo run -p novelforge-cli -- doctor
```

检查数据库连接和投影视图状态。

### Backup

```bash
cargo run -p novelforge-cli -- backup:<backup-dir>
```

备份产物包括：

- `database.sqlite`
- `manifest.json`
- `events.jsonl`
- `config.redacted.toml`

密钥不会导出；Provider 环境变量名可能出现在脱敏配置中。

### Restore

```bash
cargo run -p novelforge-cli -- restore:<backup-dir>
```

恢复要求备份目录包含：

- `manifest.json`
- `database.sqlite`

恢复流程会校验 manifest schema version，并在替换目标数据库前拒绝损坏的备份数据库。

## 数据与安全策略

- 运行时数据库默认位于 `.novelforge/`。
- `.novelforge/`、SQLite 文件、`.env`、前端环境文件、构建产物、测试报告和 docs 都被 git 忽略。
- `docs/` 在当前项目状态下是有意忽略的本地产物。
- 接口访问使用 `NOVELFORGE_SESSION_TOKEN` 做本地 session 保护；生产模式拒绝默认的 `local-dev-token`。
- API key 值只允许存在于环境变量。
- 备份配置只导出环境变量名。
- Server 返回给前端的错误信息保持粗粒度，详细错误写入服务端日志。

## API 概览

主要受保护路由：

- `GET /api/settings`
- `PUT /api/settings/provider`
- `POST /api/settings/provider/health`
- `GET /api/diagnostics`
- `GET /api/operations`
- `POST /api/jobs`
- `GET /api/jobs/:queue_job_id`
- `POST /api/jobs/:queue_job_id/cancel`
- `POST /api/jobs/:queue_job_id/retry`
- `POST /api/jobs/write-chapter`
- `GET /api/read-model/current`
- `GET /api/review/current`
- `GET /api/quality-report/current`
- `POST /api/quality-report/confirmation`
- `GET /api/novels`
- `POST /api/novels`
- `GET /api/novels/:novel_id/export`
- `GET /api/ws/jobs/:job_id`

所有受保护 HTTP 路由都需要本地 session token 请求头。

## 测试命令

常用定向测试：

```bash
cargo test -p novelforge-server diagnostics_route_returns_llm_telemetry_summary
cargo test -p novelforge-store aggregates_llm_call_diagnostics
cargo test -p novelforge-cli restore_
cd frontend && npm test -- Settings.test.tsx Editor.test.tsx
cd frontend && npm run e2e -- workbench.spec.ts
```

影响生产行为的改动提交前，应运行：

```bash
./scripts/verify.sh
```

## 发布文档

Phase 3 本地生产 Beta 验收记录在本地 docs 中：

```text
docs/release/PHASE-3-BETA-CHECKLIST.md
docs/release/PHASE-3-BETA-ACCEPTANCE-REPORT.md
```

由于 `docs/` 被忽略，这些发布文档默认是本地产物。除非项目负责人明确要求 force-add，否则不要提交 docs 内容。

## 开发约定

- 保持改动范围聚焦。
- 优先沿用现有 crate 边界和本地 helper API。
- 用户可见行为和持久化边界需要补测试。
- 不提交 e2e 生成产物。
- 不提交密钥。
- 项目提交信息使用中文。
