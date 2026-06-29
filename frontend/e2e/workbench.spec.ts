import { expect, type Page, test } from "@playwright/test";

test.describe.configure({ mode: "serial" });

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
  return response.json() as Promise<{ novel_id: string; title: string }>;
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

test("shows the workbench dashboard smoke signals", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  const job = await seedDraftForNovel(
    page,
    novel.novel_id,
    "The elder announces the hidden ember secret before the whole sect.",
  );
  expect(job.accepted_scene_count).toBe(0);
  expect(job.blocked_scene_count).toBe(1);

  const startedAt = Date.now();
  await page.goto("/");

  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  expect(Date.now() - startedAt).toBeLessThan(2_000);
  await expect(page.getByRole("button", { name: "继续写作" })).toBeVisible();
  await expect(page.getByText(novel.title, { exact: true })).toBeVisible();

  const riskMetric = page
    .getByText("风险", { exact: true })
    .locator("xpath=ancestor::div[.//*[normalize-space()='90']][1]");

  await expect(riskMetric).toBeVisible();
  await expect(riskMetric).toContainText("90");

  await page.getByRole("button", { name: "继续写作" }).click();
  await expect(page.getByRole("heading", { name: "编辑器" })).toBeVisible();
  const draft = page.getByLabel("场景草稿");
  await expect(draft).toBeVisible();
  await draft.fill("Lin Chen hides the ember clue and wins through discipline.");
  await page.getByRole("button", { name: "提交章节" }).click();

  await expect(page.getByText("事件流 已连接")).toBeVisible();
  await expectTaskStatusValue(page, "已接受", "1");
  await expectTaskStatusValue(page, "步骤", "任务已完成");

  await expectActionUnderBudget(
    page,
    () => page.getByText("审稿", { exact: true }).click(),
    () => expect(page.getByText("最终结论：通过，致命问题：0 项")).toBeVisible(),
    500,
  );

  await page.reload();
  await expect(page.getByRole("heading", { name: "审稿仲裁" })).toBeVisible();
  await expect(page.getByText("最终结论：通过，致命问题：0 项")).toBeVisible();
  await expect(page.getByText("无致命问题")).toBeVisible();
});

test("submitted safe draft clears fatal blocker", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  const job = await seedDraftForNovel(
    page,
    novel.novel_id,
    "The elder announces the hidden ember secret before the whole sect.",
  );
  expect(job.accepted_scene_count).toBe(0);
  expect(job.blocked_scene_count).toBe(1);

  await page.goto("/");
  await page.getByRole("button", { name: "打开审稿" }).click();
  await expect(page.getByText("最终结论：已阻断，致命问题：1 项")).toBeVisible();

  await page.getByRole("button", { name: "在编辑器中修复" }).click();
  await expect(page.getByRole("heading", { name: "编辑器" })).toBeVisible();

  const draft = page.getByLabel("场景草稿");
  await expect(draft).toBeVisible();
  await draft.fill("Lin Chen hides the ember clue and wins through discipline.");
  await page.getByRole("button", { name: "提交章节" }).click();

  await expect(page.getByText("事件流 已连接")).toBeVisible();
  await expectTaskStatusValue(page, "已接受", "1");
  await expectTaskStatusValue(page, "步骤", "任务已完成");

  await page.getByText("审稿", { exact: true }).click();
  await expect(page.getByText("最终结论：通过，致命问题：0 项")).toBeVisible();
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
