# NovelForge V2 Frontend Remediation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **2026-07-03 清理说明：** 后端整改已在提交 `9134267` 完成，`demo-seed` 已会创建可被 `/api/novels` 返回的示例小说，V2 写章、字数设置、返修中断、分支执行器、世界规则注入和 E2E 后端闭环已落地。本计划现在只用于剩余前端入口与视觉体验整改；其中涉及 demo-seed 后端写库的 Task 3 已过期，不应再执行。

**Goal:** 让用户打开前端后第一眼看到设计稿要求的 V2 多 Agent 分屏工作台，并修复 demo 数据、默认编辑器状态、测试和文档中导致“功能已接入但体验未重写”的问题。

**Architecture:** 以 `Editor` 的 V2 `SeriesWorkbench` 作为主产品入口，`Dashboard` 降级为次级概览页。当前小说选择必须来自真实 `novels` API 或新建小说结果；编辑器章节/场景标题必须来自章节列表、当前 read model 或明确空状态，禁止继续使用固定 demo 文案作为真实状态。验收以真实浏览器首屏为准，而不是只看组件单测或 API 功能覆盖。

**Tech Stack:** React 18、Zustand、Vite、Vitest、Playwright、Rust/Axum、SQLite/sqlx、Cargo workspace。

---

## 当前审查结论

### P0: 默认首屏不是 V2 设计稿工作台

**证据：**
- `frontend/src/stores/sessionStore.ts` 默认 `currentPage: "dashboard"`。
- `frontend/src/app/App.tsx` 默认渲染 `Dashboard`。
- 真实访问 `http://127.0.0.1:5173/` 首屏显示 `NovelForge 工作台` 概览和“继续写作”，不是设计稿要求的左侧 Agent 群聊 + 右侧正文预览分屏。

**影响：** 用户即使代码包含 V2 组件，也会认为前端未重写。

### 已解决: demo-seed 可创建前端可选 demo 小说

**当前状态：**
- 后端提交 `9134267` 已让 `demo-seed` 写入 `novels` 元数据。
- CLI 测试和 Playwright E2E 已覆盖 demo-seed 后可看到 `Ember Ascendant`。
- 前端剩余工作是默认入口与视觉层级整改，不再需要修改 demo-seed 后端逻辑。

**影响：** 原 Task 3 已过期，保留在文档中仅作历史背景。

### P1: 编辑器仍泄漏固定 demo 状态

**证据：**
- `frontend/src/stores/editorStore.ts` 默认章节固定为 `editor.demo.chapterSeven.title`，场景固定为 `editor.demo.sceneThree.title`。
- 新建真实小说后，编辑器仍显示“第七章：债炉 / 场景三”，与当前小说无关。

**影响：** 真实项目状态和 demo 夹具混在一起，V2 工作台可信度下降。

### P1: V2 工作台没有替换旧编辑器体验，只是插入在旧页面中间

**证据：**
- `frontend/src/pages/Editor.tsx` 先渲染旧标题栏、恢复控制、各类审批块，再渲染 `SeriesWorkbench`，后面继续渲染旧的场景草稿、实时生成预览、章节承诺、场景看板等面板。
- 首屏仍被“起草工作台/编辑器/恢复控制”占据，V2 分屏不是第一视觉层。

**影响：** 设计稿要求的“前端从单页工作台重塑为多 Agent 群聊协作界面”没有成立。

### P1: e2e 没有防止视觉/入口回归

**证据：**
- `frontend/e2e/workbench.spec.ts` 仍断言 Dashboard 标题 `NovelForge 工作台`。
- e2e 通过 API 创建小说后点击“继续写作/编辑器”，没有断言 `/` 首屏就是 V2 分屏。
- 没有断言“第七章：债炉”不得出现在新建小说的默认编辑器中。

**影响：** 测试能通过，但无法证明前端按设计稿重写。

### P2: 审计文档和 README 口径过度乐观

**证据：**
- `docs/development/novelforge-v2-audit.md` 曾把前端交互和 Diff 按“已覆盖”表述，但没有记录默认入口和视觉重写缺口。
- `README.md` 的 demo 启动说明与真实 API 状态不一致。

**影响：** 后续验收会继续被“功能覆盖”误导。

---

## File Map

**Frontend state and shell**
- Modify: `frontend/src/stores/sessionStore.ts`
  - 默认页面、持久化 session、当前小说选择状态。
- Modify: `frontend/src/app/AppShell.tsx`
  - 小说自动选择、空状态入口、导航主次关系。
- Modify: `frontend/src/app/App.tsx`
  - 页面映射与默认主体验。
- Modify: `frontend/src/app/App.test.tsx`
  - 默认入口和自动选中小说测试。

**Editor and V2 workbench**
- Modify: `frontend/src/pages/Editor.tsx`
  - V2 工作台首屏化；真实章节/场景标题来源；旧面板降级。
- Modify: `frontend/src/pages/Editor.test.tsx`
  - 新小说不显示 demo 章节；V2 分屏首屏断言。
- Modify: `frontend/src/stores/editorStore.ts`
  - 移除默认 demo 章节作为真实状态；只保留本地草稿缓存或测试夹具。
- Modify: `frontend/src/components/SeriesWorkbench.tsx`
  - 必要时补充空状态和布局密度，确保成为主工作台。

**Demo seed and backend data**
- 已由提交 `9134267` 完成，不属于本前端计划剩余工作。

**E2E and visual guardrails**
- Modify: `frontend/e2e/workbench.spec.ts`
  - 首屏 V2 分屏验收。
  - demo/new novel 路径验收。
  - 禁止新小说显示 demo 章节标题。
- Modify: `frontend/e2e/performance.spec.ts`
  - 如默认入口改为 Editor，更新进入路径。

**Docs**
- Modify: `README.md`
  - 修正 demo-seed 本地体验说明。
- Modify: `docs/development/novelforge-v2-audit.md`
  - 记录本次入口/视觉整改结果。该目录被 `.gitignore` 忽略，作为本地审计材料保留。

---

## Task 1: 用失败测试固定“默认入口必须是 V2 分屏”

**Files:**
- Modify: `frontend/src/app/App.test.tsx`
- Modify: `frontend/e2e/workbench.spec.ts`

- [ ] **Step 1: 添加 App 单测，证明当前默认入口错误**

在 `frontend/src/app/App.test.tsx` 增加测试：

```tsx
it("opens the V2 split workbench as the default product surface when a novel exists", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn().mockImplementation((url: string) => {
      if (url === "/api/novels") {
        return Promise.resolve({
          ok: true,
          json: () =>
            Promise.resolve({
              novels: [
                {
                  novel_id: "00000000-0000-0000-0000-000000000201",
                  title: "Ash Crown",
                  genre: "xuanhuan",
                  status: "drafting",
                },
              ],
            }),
        });
      }

      if (String(url).includes("/api/novels/00000000-0000-0000-0000-000000000201/current")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve(mockCurrentReadModel()),
        });
      }

      if (String(url).includes("/chapters")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ chapters: [] }),
        });
      }

      return Promise.resolve({
        ok: true,
        json: () => Promise.resolve({}),
      });
    }),
  );

  render(<App />);

  expect(await screen.findByText("群聊协作")).toBeTruthy();
  expect(screen.getByText("正文预览")).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "NovelForge 工作台" })).toBeNull();
});
```

- [ ] **Step 2: 运行测试确认失败**

Run:

```bash
cd frontend && npm test -- src/app/App.test.tsx
```

Expected before fix:

```text
FAIL ... expected 群聊协作 / 正文预览, found Dashboard first screen
```

- [ ] **Step 3: 添加 e2e 首屏验收**

在 `frontend/e2e/workbench.spec.ts` 增加：

```ts
test("default first viewport is the V2 agent manuscript workbench", async ({ page }) => {
  await createNovelViaApi(page, "V2 First View");

  await page.goto("/");

  await expect(page.getByText("群聊协作")).toBeVisible();
  await expect(page.getByText("正文预览")).toBeVisible();
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toHaveCount(0);
});
```

- [ ] **Step 4: 运行 e2e 单测确认失败**

Run:

```bash
cd frontend && CI=1 npx playwright test e2e/workbench.spec.ts -g "default first viewport"
```

Expected before fix:

```text
FAIL ... 群聊协作 not visible on first viewport
```

---

## Task 2: 把 V2 工作台设为默认入口

**Files:**
- Modify: `frontend/src/stores/sessionStore.ts`
- Modify: `frontend/src/app/AppShell.tsx`
- Modify: `frontend/src/app/App.tsx`
- Test: `frontend/src/app/App.test.tsx`

- [ ] **Step 1: 修改默认页面**

在 `frontend/src/stores/sessionStore.ts` 中把 fallback 默认页改为 `editor`：

```ts
const fallback: PersistedSessionState = {
  version: 1,
  currentNovelId: null,
  currentNovelName: "Ember Ascendant",
  currentPage: "editor",
  language: "zh",
  theme: "light",
};
```

- [ ] **Step 2: 防止旧 session 把用户困在旧 Dashboard**

在 `loadPersistedSession()` 解析 persisted state 后保留用户显式页面，但当 persisted page 缺失或非法时回到 `editor`。代码形态：

```ts
currentPage: isWorkbenchPage(parsed.currentPage) ? parsed.currentPage : fallback.currentPage,
```

不要把所有旧 session 强行迁移到 `editor`，避免破坏用户手动打开设置页或审稿页的状态。

- [ ] **Step 3: 调整 AppShell 文案和导航权重**

在 `frontend/src/app/AppShell.tsx` 中保留 Dashboard 导航，但让主按钮/首屏入口指向 `editor`。当无小说时，新建小说成功后必须执行：

```ts
setCurrentNovel(created.novel_id, created.title);
setCurrentPage("editor");
```

当 `listNovels()` 自动选中第一本小说时，如果当前页面是 `dashboard` 且没有用户显式导航上下文，可以转入 `editor`：

```ts
if (response.novels.length > 0 && !selectedNovel) {
  const [firstNovel] = response.novels;
  setCurrentNovel(firstNovel.novel_id, firstNovel.title);
  if (currentPage === "dashboard") {
    setCurrentPage("editor");
  }
}
```

- [ ] **Step 4: 运行 App 单测**

Run:

```bash
cd frontend && npm test -- src/app/App.test.tsx
```

Expected:

```text
PASS src/app/App.test.tsx
```

---

## Task 3: 已过期，不执行 - demo-seed 写入可选择小说元数据

后端提交 `9134267` 已实现本任务。以下步骤保留为历史记录，不应重复执行。

**Files:**
- Modify: `crates/novelforge-engine/src/demo_runtime.rs`
- Modify: `crates/novelforge-cli/src/main.rs`
- Test: `cargo test -p novelforge-cli runs_demo_seed_and_doctor_sees_projection`

- [ ] **Step 1: 写失败测试**

扩展 `crates/novelforge-cli/src/main.rs` 的 `runs_demo_seed_and_doctor_sees_projection`：

```rust
let novels = novelforge_store::novels::list_novels(&pool).await.unwrap();
assert!(
    novels.iter().any(|novel| novel.title == "Ember Ascendant"),
    "demo-seed should create a selectable novel row for the frontend"
);
```

- [ ] **Step 2: 运行测试确认失败**

Run:

```bash
cargo test -p novelforge-cli runs_demo_seed_and_doctor_sees_projection
```

Expected before fix:

```text
FAIL demo-seed should create a selectable novel row for the frontend
```

- [ ] **Step 3: 在 seed_demo 中写 novels 元数据**

在 `crates/novelforge-engine/src/demo_runtime.rs` 的 `seed_demo` 中，先构造 demo read model，再插入小说元数据。保持幂等：

```rust
pub async fn seed_demo(pool: &SqlitePool) -> Result<WorkflowResult> {
    let demo = build_demo_read_model();
    novelforge_store::novels::insert_novel_if_absent(
        pool,
        novelforge_store::novels::NewNovel {
            novel_id: demo.novel.id,
            title: demo.novel.title.clone(),
            genre: demo.novel.genre.clone(),
            target_reader: demo.author_intent.target_reader.clone(),
            long_term_promise: demo.author_intent.long_term_promise.clone(),
        },
    )
    .await?;

    persist_mock_write_chapter(pool).await
}
```

如果当前没有 `insert_novel_if_absent`，在 `crates/novelforge-store/src/novels.rs` 新增幂等 helper：

```rust
pub async fn insert_novel_if_absent(pool: &SqlitePool, novel: NewNovel) -> Result<()> {
    ensure_local_user(pool).await?;
    let now = now_nanos();

    sqlx::query(
        r#"
        INSERT INTO novels (
            novel_id,
            owner_id,
            title,
            genre,
            status,
            target_reader,
            long_term_promise,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, 'drafting', ?, ?, ?, ?)
        ON CONFLICT(novel_id) DO NOTHING
        "#,
    )
    .bind(novel.novel_id.0.to_string())
    .bind(LOCAL_USER_ID)
    .bind(novel.title)
    .bind(novel.genre.0)
    .bind(novel.target_reader)
    .bind(novel.long_term_promise)
    .bind(now.clone())
    .bind(now)
    .execute(pool)
    .await?;

    Ok(())
}
```

- [ ] **Step 4: reset-demo 同步清理 novels**

在 `reset_demo` 中追加删除：

```rust
sqlx::query("DELETE FROM novels WHERE novel_id = ?")
    .bind(&novel_id)
    .execute(pool)
    .await?;
```

- [ ] **Step 5: 运行 CLI 定向测试**

Run:

```bash
cargo test -p novelforge-cli runs_demo_seed_and_doctor_sees_projection runs_reset_demo
```

Expected:

```text
test result: ok
```

---

## Task 4: 移除真实编辑器中的固定 demo 章节状态

**Files:**
- Modify: `frontend/src/stores/editorStore.ts`
- Modify: `frontend/src/pages/Editor.tsx`
- Modify: `frontend/src/pages/Editor.test.tsx`

- [ ] **Step 1: 写失败测试：新小说不显示 demo 章节标题**

在 `frontend/src/pages/Editor.test.tsx` 增加：

```tsx
it("does not show demo chapter labels for a newly selected novel", async () => {
  useSessionStore.setState({
    currentNovelId: "00000000-0000-0000-0000-000000000201",
    currentNovelName: "Ash Crown",
    language: "zh",
  });

  vi.stubGlobal(
    "fetch",
    vi.fn().mockImplementation((url: string) => {
      if (String(url).includes("/chapters")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve({ chapters: [] }),
        });
      }

      if (String(url).includes("/current")) {
        return Promise.resolve({
          ok: true,
          json: () => Promise.resolve(mockCurrentReadModel({ title: "Ash Crown" })),
        });
      }

      return Promise.resolve({
        ok: true,
        json: () => Promise.resolve({}),
      });
    }),
  );

  render(<Editor />);

  expect(await screen.findByText("群聊协作")).toBeTruthy();
  expect(screen.queryByText("第七章：债炉")).toBeNull();
  expect(screen.queryByText("场景三")).toBeNull();
});
```

- [ ] **Step 2: 运行测试确认失败**

Run:

```bash
cd frontend && npm test -- src/pages/Editor.test.tsx -t "does not show demo chapter labels"
```

Expected before fix:

```text
FAIL ... 第七章：债炉 is present
```

- [ ] **Step 3: 将 Editor 标题来源改成真实章节/read model**

在 `frontend/src/pages/Editor.tsx` 中新增派生标题：

```ts
const selectedChapterTitle =
  loadedChapters.find((chapter) => chapter.chapter_id === currentChapterId)?.title ??
  currentReadModel?.chapter_promise?.title ??
  "未命名章节";

const selectedSceneTitle =
  workbenchOutlineNodes[0]?.label ??
  "待规划场景";
```

然后替换：

```ts
const currentChapter = t(currentChapterKey);
const currentScene = t(currentSceneTitleKey);
```

为：

```ts
const currentChapter = selectedChapterTitle;
const currentScene = selectedSceneTitle;
```

如果当前 `Editor.tsx` 还没有保存 `loadedChapters` 或 `currentReadModel` state，先把 `loadChapterPreview()` 中已经拿到的章节列表和 read model 保存为局部 state。不要继续从 `editorStore` 读取 demo 翻译 key 作为真实标题。

- [ ] **Step 4: 降级 editorStore 的 demo 数据为测试夹具**

在 `frontend/src/stores/editorStore.ts` 中删除 `currentChapterKey/currentSceneTitleKey` 这类真实 UI 状态，保留：

```ts
type EditorState = {
  currentSceneId: string | null;
  draft: string;
  sceneDrafts: Record<string, string>;
  saveState: SaveState;
  setCurrentScene: (sceneId: string | null) => void;
  setDraft: (draft: string) => void;
  markSaved: () => void;
};
```

测试中需要 demo 场景时，从测试文件内构造 fixture，不要让生产 store 默认加载 `editor.demo.*`。

- [ ] **Step 5: 运行 Editor 单测**

Run:

```bash
cd frontend && npm test -- src/pages/Editor.test.tsx
```

Expected:

```text
PASS src/pages/Editor.test.tsx
```

---

## Task 5: 让 V2 分屏成为 Editor 首屏，旧面板降级到二级区域

**Files:**
- Modify: `frontend/src/pages/Editor.tsx`
- Modify: `frontend/src/components/SeriesWorkbench.tsx`
- Modify: `frontend/src/pages/Editor.test.tsx`
- Modify: `frontend/e2e/workbench.spec.ts`

- [ ] **Step 1: 写失败测试：恢复控制不能在 V2 分屏前出现**

在 `frontend/src/pages/Editor.test.tsx` 增加顺序断言：

```tsx
it("renders the V2 split workbench before legacy recovery controls", async () => {
  useSessionStore.setState({
    currentNovelId: "00000000-0000-0000-0000-000000000201",
    currentNovelName: "Ash Crown",
    language: "zh",
  });

  render(<Editor />);

  const screenText = await screen.findByText("群聊协作");
  expect(screenText).toBeTruthy();

  const bodyText = document.body.textContent ?? "";
  expect(bodyText.indexOf("群聊协作")).toBeLessThan(bodyText.indexOf("任务与草稿恢复"));
});
```

- [ ] **Step 2: 运行测试确认失败**

Run:

```bash
cd frontend && npm test -- src/pages/Editor.test.tsx -t "V2 split workbench before legacy"
```

Expected before fix:

```text
FAIL ... 任务与草稿恢复 appears before 群聊协作
```

- [ ] **Step 3: 重排 Editor JSX**

在 `frontend/src/pages/Editor.tsx` 中按此顺序渲染：

```tsx
return (
  <div className="flex min-h-[calc(100dvh-0px)] w-full flex-col gap-4 px-4 py-4 sm:px-6">
    <EditorTopBar ... />

    {currentNovelId ? (
      <SeriesWorkbench ... />
    ) : (
      <EditorEmptyState onCreateNovel={...} />
    )}

    <EditorSecondaryTools>
      <RecoveryControls ... />
      <LegacyDraftPanel ... />
      <ChapterPipelinePanel ... />
    </EditorSecondaryTools>
  </div>
);
```

如果不拆新组件，至少把现有 `SeriesWorkbench` JSX 移到 `TaskStatusBar` 后第一块，并把恢复控制、旧 textarea、场景看板放到 `details` 或名为“高级/诊断”的二级区域。

- [ ] **Step 4: 调整 SeriesWorkbench 尺寸**

在 `frontend/src/components/SeriesWorkbench.tsx` 的根容器确保桌面首屏接近设计稿 2/5 + 3/5：

```tsx
<section className="grid min-h-[calc(100dvh-8rem)] gap-4 lg:grid-cols-[minmax(320px,2fr)_minmax(0,3fr)]">
```

避免把分屏塞进窄 `max-w-7xl` 卡片里导致像旧 Dashboard 的组件块。

- [ ] **Step 5: 运行前端测试**

Run:

```bash
cd frontend && npm test -- src/pages/Editor.test.tsx src/components/SeriesWorkbench.test.tsx
```

Expected:

```text
PASS
```

---

## Task 6: 修复 README 和审计口径

**Files:**
- Modify: `README.md`
- Modify: `docs/development/novelforge-v2-audit.md`

- [ ] **Step 1: README demo 说明必须匹配真实路径**

将 README 中 demo 段落改为：

```markdown
cargo run -p novelforge-cli -- demo-seed

刷新浏览器后，应用会自动选择 `Ember Ascendant` 并进入 V2 Agent 分屏工作台。
如果没有自动选择，打开开发者工具清理 `novelforge.session.v1` 后刷新。
```

- [ ] **Step 2: 审计文档记录本次整改**

在 `docs/development/novelforge-v2-audit.md` 增加一行：

```markdown
| 前端入口重塑 | 默认入口为 V2 多 Agent 分屏工作台；空库显示创建小说引导；demo-seed 后可自动选择演示小说；旧 Dashboard 仅作为次级概览页 | `AppShell.tsx`、`Editor.tsx`、`workbench.spec.ts` |
```

- [ ] **Step 3: 文档空白检查**

Run:

```bash
git diff --check README.md
```

Expected:

```text
# no output
```

---

## Task 7: 加真实浏览器视觉验收护栏

**Files:**
- Modify: `frontend/e2e/workbench.spec.ts`

- [ ] **Step 1: 新增桌面首屏结构断言**

在 e2e 中增加：

```ts
test("V2 workbench first viewport has chat and manuscript columns", async ({ page }) => {
  await createNovelViaApi(page, "V2 Layout Check");

  await page.goto("/");

  const chat = page.getByText("群聊协作");
  const manuscript = page.getByText("正文预览");

  await expect(chat).toBeVisible();
  await expect(manuscript).toBeVisible();

  const chatBox = await chat.boundingBox();
  const manuscriptBox = await manuscript.boundingBox();
  expect(chatBox?.x ?? 0).toBeLessThan(manuscriptBox?.x ?? 0);
});
```

- [ ] **Step 2: 新增移动端非重叠断言**

```ts
test("V2 workbench mobile layout keeps primary controls visible", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await createNovelViaApi(page, "V2 Mobile Check");

  await page.goto("/");

  await expect(page.getByText("群聊协作")).toBeVisible();
  await expect(page.getByText("正文预览")).toBeVisible();
  await expect(page.getByRole("textbox", { name: "群聊输入" })).toBeVisible();
});
```

- [ ] **Step 3: 运行定向 e2e**

Run:

```bash
cd frontend && CI=1 npx playwright test e2e/workbench.spec.ts
```

Expected:

```text
13+ tests passed, 0 failed
```

---

## Task 8: 全量验证与提交

**Files:**
- All modified files from previous tasks.

- [ ] **Step 1: 格式化**

Run:

```bash
cargo fmt
```

- [ ] **Step 2: Rust 定向测试**

Run:

```bash
cargo test -p novelforge-cli runs_demo_seed_and_doctor_sees_projection runs_reset_demo
```

Expected:

```text
test result: ok
```

- [ ] **Step 3: 前端单测**

Run:

```bash
cd frontend && npm test -- src/app/App.test.tsx src/pages/Editor.test.tsx src/components/SeriesWorkbench.test.tsx
```

Expected:

```text
PASS
```

- [ ] **Step 4: 前端类型检查**

Run:

```bash
cd frontend && npx tsc --noEmit
```

Expected:

```text
# no type errors
```

- [ ] **Step 5: 真实浏览器 e2e**

Run:

```bash
cd frontend && CI=1 npx playwright test e2e/workbench.spec.ts
```

Expected:

```text
0 failed
```

- [ ] **Step 6: 全量验证**

Run:

```bash
./scripts/verify.sh
```

Expected:

```text
Rust tests pass, frontend build/test/e2e pass, audit reports 0 moderate vulnerabilities
```

- [ ] **Step 7: 空白检查**

Run:

```bash
git diff --check
```

Expected:

```text
# no output
```

- [ ] **Step 8: 提交**

Run:

```bash
git add README.md crates frontend scripts
git commit -m "修复：重塑 V2 前端默认工作台入口"
```

`docs/` 按项目约定被 `.gitignore` 忽略；如需保存整改计划到仓库，需要先由用户确认是否改变该约定。

---

## Acceptance Checklist

- [ ] 打开 `http://127.0.0.1:5173/`，有小说时首屏直接是 Agent 群聊 + 正文预览分屏。
- [ ] 空库时首屏是 V2 创建/引导入口，不是旧 Dashboard 概览。
- [ ] `cargo run -p novelforge-cli -- demo-seed` 后刷新浏览器可自动选择 `Ember Ascendant`。
- [ ] 新建小说不会显示“第七章：债炉”“场景三”等 demo 状态。
- [ ] 旧 Dashboard 不再作为默认首屏，只作为次级概览。
- [ ] `frontend/e2e/workbench.spec.ts` 覆盖默认首屏、移动端和 demo seed 路径。
- [ ] `./scripts/verify.sh` 和 `git diff --check` 通过。

---

## Self-Review

**Spec coverage:** 覆盖设计稿的前端重塑、默认体验、群聊/正文分屏、空状态、demo 本地体验和视觉验收。后端 event sourcing 不在本整改范围内。

**Completeness scan:** 本计划没有未展开的任务。所有任务都有文件、测试命令和预期结果。

**Type consistency:** 计划中涉及的现有类型和文件来自当前代码：`WorkbenchPage`、`useSessionStore`、`SeriesWorkbench`、`Editor`、`listNovels`、`seed_demo`。新增 `insert_novel_if_absent` 已在 Task 3 中给出完整签名和实现形态。
