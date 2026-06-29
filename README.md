[中文](#novelforge) | [English](#novelforge-1)

# NovelForge

**本地优先的 AI 辅助长篇网文创作工作台。**

你在本地编辑草稿，AI 帮你扩写章节，审稿系统自动检查设定矛盾——所有数据留在自己机器上，不需要云服务。

---

## 功能概览

### AI 辅助写作
编辑场景草稿，提交后由 LLM 生成完整章节内容。支持 Mock 模式（本地模拟，无需 API Key）和真实 API 模式（OpenAI 兼容接口，如 OpenAI / DeepSeek 等）。

### 审稿仲裁
Auditor Agent 自动审查章节，检测知识泄漏、设定矛盾等问题，按致命/重要/建议三级分类，附带证据引用和修改建议。可人工确认或标记误报。

### 故事线管理
追踪主线/支线/暗线的推进状态，标记遗忘风险，确保承诺兑现。

### 本地优先
- 数据存本地 SQLite，不依赖任何云服务
- API Key 只存环境变量，不落库、不入备份
- 导出/备份/恢复一键完成

---

## 快速开始

### 环境要求

- **Rust**（版本见 `rust-toolchain.toml`）
- **Node.js** + npm

### 安装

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

### 加载演示数据

```bash
cargo run -p novelforge-cli -- demo-seed
```

刷新浏览器即可看到预置的小说、章节和审稿数据，完整体验全流程。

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

### 备份与恢复

```bash
# 备份
cargo run -p novelforge-cli -- backup:./backups/2026-07-01

# 恢复
cargo run -p novelforge-cli -- restore:./backups/2026-07-01
```

---

## 技术栈

| 层 | 技术 |
|---|---|
| 后端 | Rust (Axum, Tokio, SQLx) |
| 数据库 | SQLite |
| LLM | OpenAI-Compatible API + 内置 Mock Provider |
| 前端 | React 18 + Vite + TypeScript + Tailwind CSS + Zustand |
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

### Local-First
- All data in local SQLite — no cloud dependency
- API keys live only in environment variables, never in the database or backups
- Export, backup, and restore in one command

---

## Quick Start

### Requirements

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

### Load Demo Data

```bash
cargo run -p novelforge-cli -- demo-seed
```

Refresh to explore preloaded novels, chapters, and review data.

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

### Backup & Restore

```bash
# Backup
cargo run -p novelforge-cli -- backup:./backups/2026-07-01

# Restore
cargo run -p novelforge-cli -- restore:./backups/2026-07-01
```

---

## Tech Stack

| Layer | Technology |
|---|---|
| Backend | Rust (Axum, Tokio, SQLx) |
| Database | SQLite |
| LLM | OpenAI-Compatible API + built-in Mock Provider |
| Frontend | React 18 + Vite + TypeScript + Tailwind CSS + Zustand |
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

