import { expect, type Page, test } from "@playwright/test";
import { execFile } from "node:child_process";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const e2eDatabaseUrl = "sqlite:.novelforge-e2e/novelforge.sqlite";
const sessionHeader = { "x-novelforge-session": "local-dev-token" };

type NovelSummary = { novel_id: string; title: string };

async function createNovelViaApi(page: Page, title = `Ash Crown ${Date.now()}`) {
  const response = await page.request.post("/api/novels", {
    headers: { "content-type": "application/json", ...sessionHeader },
    data: {
      title,
      target_reader: "Progression readers",
      long_term_promise: "A fallen heir rebuilds a flame empire.",
    },
  });
  expect(response.ok()).toBeTruthy();
  return response.json() as Promise<NovelSummary>;
}

async function createChapterViaApi(page: Page, novelId: string, content = "") {
  const response = await page.request.post(`/api/novels/${novelId}/chapters`, {
    headers: { "content-type": "application/json", ...sessionHeader },
    data: {
      title: "第一章 余烬",
      draft: content,
      length_target_min: 5200,
      length_target_max: 5600,
    },
  });
  expect(response.ok()).toBeTruthy();
  return response.json() as Promise<{ chapter_id: string }>;
}

async function openEditor(page: Page) {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  await expect(page.getByRole("link", { name: "小说" }).first()).toHaveAttribute("href", /\/studio\/novel\//);
  await page.getByRole("link", { name: "小说" }).first().click();
  await expect(page.getByTestId("novel-v2-workbench")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Director 对话" })).toBeVisible();
}

async function selectWorkspaceTab(page: Page, name: "档案" | "章节" | "写作" | "修订") {
  const workspace = page.getByTestId("novel-right-workspace");
  // 章节面板内的删除/新建按钮 aria-label 含"章节"，必须精确匹配 tab 按钮。
  await workspace.getByRole("button", { name, exact: true }).click();
  await expect(workspace.getByRole("button", { name, exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
}

test("shows a clean empty state without demo data", async ({ page }) => {
  await page.route("**/api/novels", async (route) => {
    if (route.request().method() === "GET") {
      await route.fulfill({
        contentType: "application/json",
        body: JSON.stringify({ novels: [] }),
      });
      return;
    }
    await route.fallback();
  });

  const startedAt = Date.now();
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  expect(Date.now() - startedAt).toBeLessThan(2_000);
  await expect(page.getByText("请先创建或选择一部小说。")).toBeVisible();
  await expect(page.getByText("Hidden ember path")).toHaveCount(0);
});

test("shows the seeded demo novel as a selectable workbench novel", async ({ page }) => {
  await execFileAsync("cargo", ["run", "-p", "novelforge-cli", "--", "demo-seed"], {
    cwd: "..",
    env: { ...process.env, NOVELFORGE_DATABASE_URL: e2eDatabaseUrl },
  });

  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  // 侧栏"当前作品"卡与仪表盘眉题都渲染书名，断言可点击的作品卡本身。
  await expect(
    page.getByRole("button", { name: /Ember Ascendant/ }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "继续写作" })).toBeVisible();
});

test("renders the frozen split workbench and opening choices", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  await openEditor(page);

  await expect(page.getByRole("heading", { name: novel.title })).toBeVisible();
  await expect(page.getByTestId("novel-split-layout")).toHaveAttribute("data-left-panel", "Agent chat");
  await expect(page.getByTestId("novel-split-layout")).toHaveAttribute("data-right-panel", "workspace");
  await expect(page.getByTestId("start-choice-message")).toBeVisible();
  await expect(page.getByTestId("start-choice-from-scratch")).toBeVisible();
  await expect(page.getByTestId("start-choice-continue-existing")).toBeVisible();
  await expect(page.getByTestId("start-choice-import-material")).toBeVisible();
  await expect(page.getByTestId("agent-chat-panel").getByRole("textbox")).toBeVisible();
  await expect(page.getByRole("button", { name: "发送" })).toBeDisabled();
});

test("supports opening flow, internal Agent roster, and word-count settings", async ({ page }) => {
  await createNovelViaApi(page);
  await openEditor(page);

  await page.getByTestId("start-choice-from-scratch").click();
  await expect(page.getByTestId("setup-choice-message")).toBeVisible();
  await page.getByTestId("setup-choice-focused").click();
  await expect(page.getByText(/先告诉我题材、主角和核心冲突/)).toBeVisible();

  await page.getByRole("button", { name: "内部协作" }).click();
  await expect(page.getByTestId("agent-roster-popover")).toBeVisible();
  await expect(page.getByText("仅 Director 与你对话")).toBeVisible();
  await page.getByRole("button", { name: "关闭 Agent 状态面板" }).last().click();
  await expect(page.getByTestId("agent-roster-popover")).toHaveCount(0);

  await page.getByTestId("word-count-target").click();
  const settings = page.getByTestId("word-count-popover");
  await expect(settings).toBeVisible();
  await settings.getByLabel("最低字数").fill("8000");
  await settings.getByLabel("最高字数").fill("12000");
  await settings.getByRole("button", { name: "保存" }).click();
  await expect(page.getByTestId("word-count-popover")).toHaveCount(0);
  await expect(page.getByTestId("word-count-target")).toContainText("1,800-2,400 字");
});

test("switches all four workspaces and edits the chapter target", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  await createChapterViaApi(page, novel.novel_id, "夜色如墨，林越盘膝坐于山巅。");
  await openEditor(page);

  await selectWorkspaceTab(page, "档案");
  await expect(page.getByTestId("dossier-workspace")).toBeVisible();
  await selectWorkspaceTab(page, "章节");
  await expect(page.getByTestId("chapter-plan-panel")).toBeVisible();
  await selectWorkspaceTab(page, "写作");
  await expect(page.getByTestId("manuscript-text")).toContainText("夜色如墨");
  await selectWorkspaceTab(page, "修订");
  await expect(page.getByTestId("revision-diff-panel")).toBeVisible();

  await page.getByTestId("word-count-target").click();
  await expect(page.getByTestId("word-count-popover")).toBeVisible();
  await page.getByLabel("最低字数").fill("6000");
  await page.getByLabel("最高字数").fill("9000");
  await page.getByTestId("word-count-popover").getByRole("button", { name: "保存" }).click();
  await expect(page.getByTestId("word-count-popover")).toHaveCount(0);
  await expect(page.getByTestId("word-count-target")).toContainText("6,000-9,000 字");
});

test("renders revision review and applies both human decisions", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  await createChapterViaApi(page, novel.novel_id, "林越低声说，自己还有退路。山风吹过。");
  await page.route("**/api/v1/novel/v2/*/workbench", async (route) => {
    const response = await route.fetch();
    const body = (await response.json()) as Record<string, unknown>;
    body.revision = {
      id: "revision-qa",
      status: "pending",
      hunks: [
        {
          id: "hunk-reject",
          before: "自己还有退路",
          after: "自己已经没有退路",
          status: "pending",
        },
        {
          id: "hunk-apply",
          before: "山风吹过",
          after: "山风从空旷的石阶间穿过",
          status: "pending",
        },
      ],
    };
    await route.fulfill({ response, json: body });
  });
  await page.route("**/api/novels/*/chapters/*/revision-hunks", async (route) => {
    await route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({
        hunk_id: "hunk-qa",
        action: "accept",
        chapter_id: "chapter-qa",
        content: "林越低声说，自己已经没有退路。山风从空旷的石阶间穿过。",
        word_count: 28,
      }),
    });
  });
  await openEditor(page);
  await selectWorkspaceTab(page, "修订");

  await expect(page.getByRole("heading", { name: "修订审查" })).toBeVisible();
  await expect(page.getByText("Before", { exact: true }).first()).toBeVisible();
  await expect(page.getByText("After", { exact: true }).first()).toBeVisible();
  await page.getByTestId("revision-hunk-hunk-reject").getByRole("button", { name: "拒绝" }).click();
  await expect(page.getByTestId("revision-hunk-hunk-reject")).toContainText("已拒绝");
  await page.getByTestId("revision-hunk-hunk-apply").getByRole("button", { name: "应用到正文" }).click();
  await expect(page.getByTestId("revision-hunk-hunk-apply")).toContainText("已应用");
});

test("persists a chapter preview after refresh", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  await createChapterViaApi(page, novel.novel_id, "刷新后仍应保留的章节正文。");
  await openEditor(page);
  await selectWorkspaceTab(page, "写作");
  await expect(page.getByTestId("manuscript-text")).toContainText("刷新后仍应保留");
  await page.reload();
  await expect(page.getByTestId("novel-v2-workbench")).toBeVisible();
  await selectWorkspaceTab(page, "写作");
  await expect(page.getByTestId("manuscript-text")).toContainText("刷新后仍应保留");
});

test("switches the core workbench copy between Chinese and English", async ({ page }) => {
  await createNovelViaApi(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  await page.getByRole("button", { name: "English" }).click();
  await expect(page.getByRole("heading", { name: "NovelForge Workbench" })).toBeVisible();
  await page.getByRole("button", { name: "中文" }).click();
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
});

test("keeps navigation actions within the local performance budget", async ({ page }) => {
  await createNovelViaApi(page);
  await openEditor(page);
  const startedAt = await page.evaluate(() => performance.now());
  for (const tab of ["档案", "章节", "写作", "修订"] as const) {
    await selectWorkspaceTab(page, tab);
  }
  const elapsed = await page.evaluate((start) => performance.now() - start, startedAt);
  expect(elapsed).toBeLessThan(1_200);
});
