import { expect, type Page, test } from "@playwright/test";
import { execFile } from "node:child_process";
import { promisify } from "node:util";

test.describe.configure({ mode: "serial" });

const execFileAsync = promisify(execFile);
const e2eDatabaseUrl = "sqlite:.novelforge-e2e/novelforge.sqlite";
const sessionStorageKey = "novelforge.session.v1";

type NovelSummary = { novel_id: string; title: string };
type ChapterSummary = { chapter_id: string; title: string };

async function createNovelViaApi(page: Page, title = `Ash Crown ${Date.now()}`) {
  const response = await page.request.post("/api/novels", {
    headers: {
      "content-type": "application/json",
      "x-novelforge-session": "local-dev-token",
    },
    data: {
      title,
      target_reader: "Progression readers",
      long_term_promise: "A fallen heir rebuilds a flame empire.",
    },
  });

  expect(response.ok()).toBeTruthy();
  return response.json() as Promise<NovelSummary>;
}

async function createChapterViaApi(page: Page, novelId: string, title = "第一章 余烬") {
  const response = await page.request.post(`/api/novels/${novelId}/chapters`, {
    headers: {
      "content-type": "application/json",
      "x-novelforge-session": "local-dev-token",
    },
    data: {
      title,
      draft: "",
      length_target_min: 5200,
      length_target_max: 5600,
    },
  });

  expect(response.ok()).toBeTruthy();
  return response.json() as Promise<ChapterSummary>;
}

async function firstChapterForNovel(page: Page, novelId: string) {
  const response = await page.request.get(`/api/novels/${novelId}/chapters`, {
    headers: {
      "x-novelforge-session": "local-dev-token",
    },
  });

  expect(response.ok()).toBeTruthy();
  const body = (await response.json()) as { chapters: ChapterSummary[] };
  return body.chapters[0] ?? createChapterViaApi(page, novelId);
}

async function selectNovelForNextLoad(page: Page, novel: NovelSummary, currentPage = "dashboard") {
  await page.addInitScript(
    ({ key, selectedNovel, pageName }) => {
      window.localStorage.setItem(
        key,
        JSON.stringify({
          version: 1,
          currentNovelId: selectedNovel.novel_id,
          currentNovelName: selectedNovel.title,
          currentPage: pageName,
          language: "zh",
          theme: "light",
        }),
      );
    },
    { key: sessionStorageKey, selectedNovel: novel, pageName: currentPage },
  );
}

async function seedDraftForNovel(page: Page, novelId: string, text: string) {
  const response = await page.request.post("/api/jobs/write-chapter", {
    headers: {
      "content-type": "application/json",
      "x-novelforge-session": "local-dev-token",
    },
    data: {
      novel_id: novelId,
      scene_drafts: [
        {
          scene_id: null,
          text,
        },
      ],
    },
  });

  expect(response.ok()).toBeTruthy();
  return response.json() as Promise<{
    accepted_scene_count: number;
    blocked_scene_count: number;
  }>;
}

async function seedChapterContent(page: Page, novelId: string, content: string) {
  const created = await page.request.post(`/api/novels/${novelId}/chapters`, {
    headers: {
      "content-type": "application/json",
      "x-novelforge-session": "local-dev-token",
    },
    data: {
      title: "第一章 余烬",
      draft: content,
    },
  });

  expect(created.ok()).toBeTruthy();
  const chapter = (await created.json()) as { chapter_id: string };

  const updated = await page.request.put(
    `/api/novels/${novelId}/chapters/${chapter.chapter_id}`,
    {
      headers: {
        "content-type": "application/json",
        "x-novelforge-session": "local-dev-token",
      },
      data: {
        content,
        status: "revising",
      },
    },
  );

  expect(updated.ok()).toBeTruthy();
  return chapter;
}

async function useGlobalWorkbenchScope(page: Page) {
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
}

async function expectTaskStatusValue(page: Page, label: string, value: string) {
  const taskStatus = page.getByLabel("任务状态");
  const tile = taskStatus
    .getByText(label, { exact: true })
    .locator("xpath=ancestor::div[contains(@class, 'grid')][1]");

  await expect(tile.getByText(value, { exact: true })).toBeVisible();
}

async function expectActionUnderBudget(
  page: Page,
  action: () => Promise<void>,
  assertion: () => Promise<void>,
  budgetMs: number,
) {
  const startedAt = await page.evaluate(() => performance.now());
  await action();
  await assertion();
  const endedAt = await page.evaluate(() => performance.now());

  expect(endedAt - startedAt).toBeLessThan(budgetMs);
}

test("shows a clean empty state without demo data", async ({ page }) => {
  await useGlobalWorkbenchScope(page);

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
    env: {
      ...process.env,
      NOVELFORGE_DATABASE_URL: e2eDatabaseUrl,
    },
  });

  await page.goto("/");

  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  await expect(page.getByText("Ember Ascendant", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "继续写作" })).toBeVisible();
});

test("shows the workbench dashboard smoke signals", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  await createChapterViaApi(page, novel.novel_id);
  await selectNovelForNextLoad(page, novel);
  const job = await seedDraftForNovel(
    page,
    novel.novel_id,
    "林辰把火种线索藏在心底。",
  );
  expect(job.accepted_scene_count).toBe(3);
  expect(typeof job.blocked_scene_count).toBe("number");

  const startedAt = Date.now();
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  expect(Date.now() - startedAt).toBeLessThan(2_000);
  await expect(page.getByRole("button", { name: "继续写作" })).toBeVisible();
  await expect(page.getByText(novel.title, { exact: true })).toBeVisible();

  const riskMetric = page
    .getByText("风险", { exact: true })
    .locator("xpath=ancestor::div[contains(@class, 'rounded')][1]");

  await expect(riskMetric).toBeVisible();
  await expect(riskMetric).toContainText(/\d+/);

  await page.getByRole("button", { name: "继续写作" }).click();
  await expect(page.getByRole("heading", { name: "编辑器" })).toBeVisible();
  const draft = page.getByLabel("场景草稿");
  await expect(draft).toBeVisible();
  await draft.fill("Lin Chen hides the ember clue and wins through discipline.");
  await page.getByRole("button", { name: "提交章节" }).click();

  await expect(page.getByText("事件流 已连接")).toBeVisible();
  await expectTaskStatusValue(page, "已接受", "3");
  await expectTaskStatusValue(page, "步骤", "任务已完成");

  await expectActionUnderBudget(
    page,
    () => page.getByText("审稿", { exact: true }).click(),
    () => expect(page.getByRole("heading", { name: "审稿仲裁" })).toBeVisible(),
    500,
  );

  await page.reload();
  await page.getByRole("button", { name: "审稿" }).first().click();
  await expect(page.getByRole("heading", { name: "审稿仲裁" })).toBeVisible();
  await expect(page.getByText(/最终结论：/)).toBeVisible();
});

test("shows revision diff controls in the editor workbench", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  await seedChapterContent(
    page,
    novel.novel_id,
    "林越低声说，自己还有退路。山风吹过。",
  );

  await page.goto("/");
  await page.getByRole("button", { name: "编辑器" }).click();
  await page.getByRole("tab", { name: "返修 Diff" }).click();

  await expect(page.getByRole("heading", { name: "返修 Diff" })).toBeVisible();
  await expect(page.getByText("1 / 1")).toBeVisible();
  await expect(
    page.getByTestId("revision-hunk-default-revision-hunk").getByText("待处理"),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "保留两者" })).toBeVisible();
  await expect(page.getByRole("button", { name: "确认此段" })).toBeVisible();
  await expect(page.getByRole("button", { name: "回退此段" })).toBeVisible();
});

test("submitted draft uses primary team counts", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  const job = await seedDraftForNovel(
    page,
    novel.novel_id,
    "林辰把火种线索藏在心底。",
  );
  expect(job.accepted_scene_count).toBe(3);
  expect(typeof job.blocked_scene_count).toBe("number");
});

test("creates a novel, edits a draft, and keeps state after reload", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "新建小说" }).click();
  await page.getByLabel("标题").fill("Ash Crown");
  await page.getByLabel("目标读者").fill("Progression readers");
  await page
    .getByLabel("长期承诺")
    .fill("A fallen heir rebuilds a flame empire.");
  await page.getByRole("button", { name: "创建" }).click();
  await expect(page.getByText("Ash Crown", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "编辑器" }).click();
  const draft = page.getByLabel("场景草稿");
  const savedDraft = page.waitForResponse(
    (response) => response.url().includes("/draft") && response.request().method() === "PUT",
  );
  await draft.fill("Lin Chen hides the ember clue from the archive.");
  await savedDraft;
  await expect(page.getByText("已保存", { exact: true })).toBeVisible();

  await page.reload();
  await expect(page.getByRole("heading", { name: "编辑器" })).toBeVisible();
  await expect(page.getByLabel("场景草稿")).toContainText("Lin Chen hides the ember clue from the archive");
});

test("creates a novel and writes the first chapter through the V2 chapter endpoint", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: "新建小说" }).click();
  await page.getByLabel("标题").fill("V2 First Chapter");
  await page.getByLabel("目标读者").fill("Progression readers");
  await page
    .getByLabel("长期承诺")
    .fill("A fallen heir rebuilds a flame empire.");
  await page.getByRole("button", { name: "创建" }).click();
  await expect(page.getByText("V2 First Chapter", { exact: true })).toBeVisible();

  const novelsResponse = await page.request.get("/api/novels", {
    headers: { "x-novelforge-session": "local-dev-token" },
  });
  expect(novelsResponse.ok()).toBeTruthy();
  const novels = (await novelsResponse.json()) as {
    novels: Array<{ novel_id: string; title: string }>;
  };
  const novel = novels.novels.find((item) => item.title === "V2 First Chapter");
  expect(novel).toBeTruthy();
  const chapter = await firstChapterForNovel(page, novel!.novel_id);

  await page.getByRole("button", { name: "编辑器" }).click();
  const draft = page.getByLabel("场景草稿");
  await draft.fill("林辰把火种线索藏在心底，借雨夜掩护通过第一场试炼。");

  const writeResponse = page.waitForResponse(
    (response) =>
      response.url().includes(`/api/novels/${novel!.novel_id}/chapters/${chapter.chapter_id}/write`) &&
      response.request().method() === "POST",
  );
  await page.getByRole("button", { name: "提交章节" }).click();
  const response = await writeResponse;

  expect(response.ok()).toBeTruthy();
  await expect(page.getByText("事件流 已连接")).toBeVisible();
  await expectTaskStatusValue(page, "已接受", "3");
});

test("switches core workbench copy between Chinese and English", async ({ page }) => {
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  await expect(page.getByRole("button", { name: "新建小说" }).first()).toBeVisible();
  await page.getByRole("button", { name: "English" }).click();
  await expect(page.getByRole("heading", { name: "NovelForge Workbench" })).toBeVisible();
  await expect(page.getByRole("button", { name: "New novel" }).first()).toBeVisible();
  await page.getByRole("button", { name: "中文" }).click();
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
});

test("shows production recovery controls", async ({ page }) => {
  await createNovelViaApi(page);
  await page.goto("/");
  await expectActionUnderBudget(
    page,
    () => page.getByRole("button", { name: "设置" }).click(),
    () => expect(page.getByText("AI 服务配置")).toBeVisible(),
    500,
  );
  await expect(page.getByText("操作历史")).toBeVisible();
  await expect(page.getByText("小说归档")).toBeVisible();
  await expect(page.getByText("备份与恢复")).toBeVisible();

  await expectActionUnderBudget(
    page,
    () => page.getByRole("button", { name: "编辑器" }).click(),
    () => expect(page.getByText("任务与草稿恢复")).toBeVisible(),
    500,
  );
  await expect(page.getByRole("button", { name: "重试任务" })).toBeVisible();
});

test("route navigation stays under the local performance budget", async ({ page }) => {
  await createNovelViaApi(page);
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();

  await expectActionUnderBudget(
    page,
    () => page.getByRole("button", { name: "编辑器" }).click(),
    () => expect(page.getByRole("heading", { name: "编辑器" })).toBeVisible(),
    500,
  );
  await expectActionUnderBudget(
    page,
    () => page.getByRole("button", { name: "审稿" }).first().click(),
    () => expect(page.getByRole("heading", { name: "审稿仲裁" })).toBeVisible(),
    500,
  );
  await expectActionUnderBudget(
    page,
    () => page.getByRole("button", { name: "设置" }).click(),
    () => expect(page.getByRole("heading", { name: "设置" })).toBeVisible(),
    500,
  );
  await expectActionUnderBudget(
    page,
    () => page.getByRole("button", { name: "概览" }).click(),
    () => expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible(),
    500,
  );
});
