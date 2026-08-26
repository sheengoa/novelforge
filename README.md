[中文](#novelforge) | [English](#novelforge-1)

# NovelForge

**本地优先的 AI 辅助长篇网文创作工作台。**

你在本地编辑草稿，AI 帮你扩写章节，审稿系统自动检查设定矛盾——所有数据留在自己机器上，不需要云服务。

## 产品定位

- NovelForge 是独立的长篇小说 Agent 产品，技术栈为 Rust/Axum + React/Vite。
- 工作台覆盖小说创建、Director 对话、档案、总纲、世界观、人物、章节计划、写作、审稿、修订、人工介入、定稿、备份和恢复。
- 服务默认使用本地 SQLite 和内置 Mock Provider，也支持接入 OpenAI-Compatible 模型服务。
- `novel-workbench/v1` 是 Rust server 与 Vite 前端共享的版本化工作台快照契约，未知版本和缺失关键字段会被拒绝。

---

## 功能概览

### AI 辅助写作
编辑场景草稿，提交后由 LLM 生成完整章节内容。支持 Mock 模式（本地模拟，无需 API Key）和真实 API 模式（OpenAI 兼容接口，如 OpenAI / DeepSeek 等）。

### 审稿仲裁
Auditor Agent 自动审查章节，检测知识泄漏、设定矛盾等问题，按致命/重要/建议三级分类，附带证据引用和修改建议。可人工确认或标记误报。

### 故事线管理
追踪主线/支线/暗线的推进状态，标记遗忘风险，确保承诺兑现。

### V2 连载工作台
编辑器提供 Agent 群聊 + 流式正文预览的分屏工作区，支持章节 CRUD、发布快照、总纲、世界观、人物库、主线进度板、偏差记录，以及「写下一章」闭环计划。

### 工作台

下图展示一个已经进入连载阶段的完整项目：档案已确认，三章分别处于已发布、草稿和计划状态，Director 对话、人物关系、剧情线、世界规则与返修内容均已载入。桌面端适合完整生产，移动端保留同一套查看与推进能力。

<table>
  <tr>
    <td width="74%" valign="top"><img width="100%" src="docs/screenshots/workbench-desktop.png" alt="NovelForge 桌面端小说工作台" /></td>
    <td width="26%" valign="top" align="center"><img width="180" style="max-width:100%;height:auto;display:block;margin:0 auto;" src="docs/screenshots/workbench-mobile.png" alt="NovelForge 移动端小说工作台" /></td>
  </tr>
</table>

### 本地优先
- 数据存本地 SQLite，不依赖任何云服务
- API Key 只存环境变量，不落库、不入备份
- 导出/备份/恢复一键完成

---

## 快速开始

### 普通用户：跨平台发布包（无需 Rust / Node.js）

从 GitHub Releases 下载与你的系统匹配的发布包并解压：

- Linux x64：运行 `./start.sh`
- macOS Intel / Apple Silicon：运行 `./start.sh`
- Windows x64：双击 `start-windows.bat`，或运行 `start-windows.ps1`

首次启动会自动定位发布包目录、创建 `.novelforge/`、生成 `.env` 和随机 session token，启动内置前端与后端，并打开浏览器。发布包可从任意当前工作目录启动；数据和配置始终保存在发布包目录中。常用运维命令：

```bash
./start.sh doctor
./start.sh backup:.novelforge/backups/pre-upgrade
./start.sh restore:.novelforge/backups/pre-upgrade
./start.sh stop
```

Windows 将上面的 `./start.sh <命令>` 替换为 `start-windows.bat <命令>`。

### 环境要求

- **Rust**（版本见 `rust-toolchain.toml`）
- **Node.js** + npm

### 安装

以下是源码开发模式，普通用户不需要执行这些步骤。

```bash
# 安装前端依赖
cd frontend && npm install && cd ..
```

### 启动

```bash
# 终端 1：启动后端
cargo run -p novelforge-server
# 默认监听 127.0.0.1:3000

# 终端 2：启动前端
cd frontend && npm run dev
# 打开 Vite 输出的本地地址（默认 http://127.0.0.1:5173）
```

源码开发模式仍然需要分别启动 Rust 后端和 Vite 前端；生产发布包由 `novelforge-server` 单进程托管 `frontend/dist`。

### 初始化可直接使用的本地工作区

```bash
cargo run -p novelforge-cli -- demo-seed
```

刷新浏览器即可进入一套已填充且可继续编辑的小说、章节、上下文和审稿工作区；你可以直接沿着完整流程继续创作，也可以随后创建其他项目。

---

## 使用指南

### 写作流程

1. **概览** → 点击「新建小说」，填写标题、目标读者、长期承诺
2. **编辑器** → 编写场景草稿，点击「提交章节」
3. 后台任务队列将草稿发给 LLM 生成完整内容
4. **审稿** → 查看仲裁结论和质量报告
5. 如有致命问题 → 点击「在编辑器中修复」→ 修改草稿 → 重新提交
6. 通过后进入下一章节

### 接入真实 AI 服务

默认使用 Mock 模式（本地模拟），如需接入真实 LLM：

1. 进入「设置」→「AI 服务配置」
2. 填写：
   - 服务类型：`openai-compatible`
   - 基础 URL：如 `https://api.openai.com/v1`
   - 模型：如 `gpt-4.1-mini`
   - API 密钥环境变量名：如 `OPENAI_COMPATIBLE_API_KEY`
3. 在 `.env` 中设置对应的环境变量值
4. 点击「检测连接」确认可用

> **安全提示**：API Key 只存在环境变量中，数据库和备份只保存变量名，密钥不会泄露。

真实服务长流程验收可使用 `scripts/verify-real-provider.sh --profile openai_compatible`。
配置 `NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_BASE_URL`、`NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_MODEL` 和 `NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_API_KEY` 后，脚本会运行真实 provider e2e，并在 `.novelforge/real-provider-matrix/trends/openai_compatible/real-provider-long-flow-trend.json` 记录端到端耗时趋势。

### 备份与恢复

```bash
# 备份
cargo run -p novelforge-cli -- backup:./backups/2026-07-01

# 恢复
cargo run -p novelforge-cli -- restore:./backups/2026-07-01
```

备份是 SQLite 整库快照，包含 V2 的章节正文、`series_state`、总纲、世界观、人物、主线、章节快照和偏差记录。恢复前会校验 manifest、SQLite integrity check 和迁移兼容性。

### 生产运维

#### Production Start Command（生产启动命令）

推荐先生成本地发布包：

```bash
./scripts/package-local-release.sh
cd .novelforge-release/<timestamp>
./start.sh
```

发布包中的 `start.sh` 会在首次启动时生成随机 token，不再需要手动设置 `NOVELFORGE_SESSION_TOKEN`。`run-production.sh` 仍保留为兼容入口。

源码工作区也可以直接启动生产模式：

```bash
cd frontend && npm run build && cd ..
NOVELFORGE_ENV=production \
NOVELFORGE_SESSION_TOKEN=<务必替换为随机长令牌> \
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
cargo run -p novelforge-server
```

源码直接启动生产模式时仍需手动提供非默认 token；`.env` 会由服务自动读取，显式环境变量优先于 `.env`。

升级前先创建本地备份：

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
  cargo run -p novelforge-cli -- backup:.novelforge/backups/pre-upgrade
```

用全新的数据库路径演练恢复：

```bash
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  cargo run -p novelforge-cli -- restore:.novelforge/backups/pre-upgrade
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  cargo run -p novelforge-cli -- doctor
```

#### Rollback Procedure（回滚流程）

停止服务，恢复上一版发布包或二进制，恢复最近一次已验证备份，运行 `doctor`，再用上一版 `.env` 和 `NOVELFORGE_SESSION_TOKEN` 启动旧版本。

#### Known Local-First Limitations（已知本地优先限制）

NovelForge 是单用户本地优先产品。SQLite 适合作为本地生产数据库，但不是分布式高可用数据库。Session Token 面向本地/私有部署保护，不等同于托管账号系统。

当前工作台快照会持久化并恢复领域事件派生的 Agent 消息、章节、任务、上下文、修订和人工介入状态；用户在群聊输入框发送的全部历史消息尚未形成独立、完整的持久化消息流。该限制不影响章节生产闭环，但刷新后不会恢复每条聊天消息的逐字记录。

---

## 技术栈

| 层 | 技术 |
|---|---|
| 后端 | Rust (Axum, Tokio, SQLx) |
| 数据库 | SQLite |
| LLM | OpenAI-Compatible API + 内置 Mock Provider |
| 前端 | React 19 + Vite + TypeScript + Tailwind CSS + Zustand |
| 测试 | Vitest + Playwright |

---

## 开发相关

### 运行测试

```bash
./scripts/verify.sh          # 全量验证（fmt + clippy + 单元测试 + e2e）
cd frontend && npm test -- --run   # 仅前端单元测试
cd frontend && npx playwright test # 仅 e2e 测试
```

### 项目结构

```text
crates/
├── novelforge-core      # 领域模型、API DTO
├── novelforge-store     # SQLite 持久化
├── novelforge-llm       # LLM Provider 抽象
├── novelforge-engine    # 工作流、Agent、后台任务
├── novelforge-server    # HTTP/WebSocket API
└── novelforge-cli       # 运维命令
frontend/                # React 工作台
```

详细的架构说明、API 文档、发布清单见 `docs/` 目录。

---

# NovelForge

**A local-first, AI-assisted workbench for long-form web novel creation.**

Write drafts locally, let AI expand chapters, and have an audit system automatically catch continuity errors — all data stays on your machine. No cloud required.

---

## Features

### AI-Assisted Writing
Edit scene drafts, submit them, and the LLM generates full chapter content. Works in Mock mode (local simulation, no API key needed) or with any OpenAI-compatible API (OpenAI, DeepSeek, etc.).

### Review & Arbitration
An Auditor Agent automatically checks chapters for knowledge leaks, continuity contradictions, and other issues — categorized as fatal, important, or suggestion — with evidence quotes and suggested fixes. Human confirmation and false-positive marking supported.

### Story Line Management
Track main arcs, subplots, and hidden plotlines with forget-risk indicators to ensure promises are kept.

### V2 Series Workbench
The editor includes a split Agent chat + streaming manuscript workbench, chapter CRUD, publish snapshots, master outline, world bible, character bible, plotline board, deviation log, and a one-click next-chapter closed-loop plan.

### Workbench

The screenshots show an active series with a confirmed dossier, three chapters across published, draft, and planned states, plus populated Director history, character relationships, plotlines, world rules, and revision work. The desktop layout supports full production; the mobile layout keeps the same review and progression flow.

<table>
  <tr>
    <td width="74%" valign="top"><img width="100%" src="docs/screenshots/workbench-desktop.png" alt="NovelForge desktop novel workbench" /></td>
    <td width="26%" valign="top" align="center"><img width="180" style="max-width:100%;height:auto;display:block;margin:0 auto;" src="docs/screenshots/workbench-mobile.png" alt="NovelForge mobile novel workbench" /></td>
  </tr>
</table>

### Local-First
- All data in local SQLite — no cloud dependency
- API keys live only in environment variables, never in the database or backups
- Export, backup, and restore in one command

---

## Quick Start

### End users: portable release (no Rust / Node.js required)

Download the release archive for your platform from GitHub Releases and extract it:

- Linux x64: run `./start.sh`
- macOS Intel / Apple Silicon: run `./start.sh`
- Windows x64: double-click `start-windows.bat`, or run `start-windows.ps1`

The first start creates `.env`, `.novelforge/`, and a random session token, starts the bundled frontend and backend, and opens the browser. The package can be started from any working directory; data and configuration remain beside the package. Common operations are:

```bash
./start.sh doctor
./start.sh backup:.novelforge/backups/pre-upgrade
./start.sh restore:.novelforge/backups/pre-upgrade
./start.sh stop
```

On Windows, use `start-windows.bat <command>` instead.

### Requirements

The following requirements apply only to source development mode.

- **Rust** (see `rust-toolchain.toml`)
- **Node.js** + npm

### Install

```bash
cd frontend && npm install && cd ..
```

### Run

```bash
# Terminal 1: Backend
cargo run -p novelforge-server
# Listens on 127.0.0.1:3000

# Terminal 2: Frontend
cd frontend && npm run dev
# Open the Vite URL (default http://127.0.0.1:5173)
```

### Initialize a Ready-to-Use Local Workbench

```bash
cargo run -p novelforge-cli -- demo-seed
```

Refresh to enter a populated, editable novel workbench with chapters, context, and review state. Continue the full writing workflow directly, or create additional projects afterwards.

---

## Usage

### Writing Workflow

1. **Dashboard** → Click **New novel**, set title and creative direction
2. **Editor** → Write scene drafts, click **Submit chapter**
3. The background job queue sends drafts to the LLM for generation
4. **Review** → Check the arbitration verdict and quality report
5. If fatal issues found → Click **Repair in editor** → Fix → Resubmit
6. Once cleared, move to the next chapter

### Connecting a Real AI Service

Default is Mock mode. To use a real LLM:

1. Go to **Settings** → **AI Service Config**
2. Fill in:
   - Service kind: `openai-compatible`
   - Base URL: e.g. `https://api.openai.com/v1`
   - Model: e.g. `gpt-4.1-mini`
   - API key env var name: e.g. `OPENAI_COMPATIBLE_API_KEY`
3. Set the actual key value in `.env`
4. Click **Check connection**

> **Security**: API keys exist only in environment variables. The database and backups store only variable names — keys are never persisted.

For real-service long-flow validation, run `scripts/verify-real-provider.sh --profile openai_compatible`.
After setting `NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_BASE_URL`, `NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_MODEL`, and `NOVELFORGE_REAL_PROVIDER_OPENAI_COMPATIBLE_API_KEY`, the script runs the real provider e2e and writes the end-to-end timing trend to `.novelforge/real-provider-matrix/trends/openai_compatible/real-provider-long-flow-trend.json`.

### Backup & Restore

```bash
# Backup
cargo run -p novelforge-cli -- backup:./backups/2026-07-01

# Restore
cargo run -p novelforge-cli -- restore:./backups/2026-07-01
```

Backups are full SQLite snapshots and include V2 chapter content, `series_state`, master outline, world bible, characters, plotlines, chapter snapshots, and deviation records. Restore validates the manifest, SQLite integrity, and migration compatibility before replacing the target database.

### Production Operations

#### Production Start Command

Recommended local release package flow:

```bash
./scripts/package-local-release.sh
cd .novelforge-release/<timestamp>
./start.sh
```

The package start script generates a random token on first start. `run-production.sh` remains as a compatibility wrapper.

You can also run production mode from the source workspace:

```bash
cd frontend && npm run build && cd ..
NOVELFORGE_ENV=production \
NOVELFORGE_SESSION_TOKEN=<change-this-token> \
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
cargo run -p novelforge-server
```

Before an upgrade, create a local backup:

```bash
NOVELFORGE_DATABASE_URL=sqlite:.novelforge/novelforge.sqlite \
  cargo run -p novelforge-cli -- backup:.novelforge/backups/pre-upgrade
```

Rehearse restore into a fresh database path:

```bash
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  cargo run -p novelforge-cli -- restore:.novelforge/backups/pre-upgrade
NOVELFORGE_DATABASE_URL=sqlite:/tmp/novelforge-restore-check.sqlite \
  cargo run -p novelforge-cli -- doctor
```

#### Rollback Procedure

Stop the server, restore the previous release package or binary, restore the last verified backup, run `doctor`, then start the previous release with the previous `.env` and `NOVELFORGE_SESSION_TOKEN`.

#### Known Local-First Limitations

NovelForge is a single-user local-first product. SQLite is the production database for local use, not a distributed high-availability datastore. The session token protects local/private deployments and is not a hosted account system.

---

## Tech Stack

| Layer | Technology |
|---|---|
| Backend | Rust (Axum, Tokio, SQLx) |
| Database | SQLite |
| LLM | OpenAI-Compatible API + built-in Mock Provider |
| Frontend | React 19 + Vite + TypeScript + Tailwind CSS + Zustand |
| Testing | Vitest + Playwright |

---

## Development

### Running Tests

```bash
./scripts/verify.sh               # Full suite (fmt + clippy + unit + e2e)
cd frontend && npm test -- --run   # Frontend unit tests only
cd frontend && npx playwright test # E2E tests only
```

### Project Structure

```text
crates/
├── novelforge-core      # Domain models, API DTOs
├── novelforge-store     # SQLite persistence
├── novelforge-llm       # LLM Provider abstraction
├── novelforge-engine    # Workflows, agents, background jobs
├── novelforge-server    # HTTP/WebSocket API
└── novelforge-cli       # CLI ops
frontend/                # React workbench
```

See `docs/` for architecture details, API reference, and release checklists.
