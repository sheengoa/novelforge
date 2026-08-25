import { expect, type Page, test } from "@playwright/test";

const sessionHeader = { "x-novelforge-session": "local-dev-token" };

async function createNovel(page: Page) {
  const response = await page.request.post("/api/novels", {
    headers: { "content-type": "application/json", ...sessionHeader },
    data: {
      title: `Performance Novel ${Date.now()}`,
      target_reader: "Progression readers",
      long_term_promise: "A fallen heir rebuilds a flame empire.",
    },
  });
  expect(response.ok()).toBeTruthy();
  return (await response.json()) as { novel_id: string };
}

async function createChapter(page: Page, novelId: string, index: number) {
  const content = `第 ${index} 章正文：林越沿着雷劫峰石阶向上，审稿标记保持稀疏。`;
  const response = await page.request.post(`/api/novels/${novelId}/chapters`, {
    headers: { "content-type": "application/json", ...sessionHeader },
    data: { title: `第 ${index} 章`, draft: content },
  });
  expect(response.ok()).toBeTruthy();
}

async function openEditor(page: Page) {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();
  await expect(page.getByRole("link", { name: "小说" }).first()).toHaveAttribute("href", /\/studio\/novel\//);
  await page.getByRole("link", { name: "小说" }).first().click();
  await expect(page.getByTestId("novel-v2-workbench")).toBeVisible();
}

test("loads a populated chapter preview under the local interaction budget", async ({ page }) => {
  const novel = await createNovel(page);
  for (let index = 1; index <= 12; index += 1) {
    await createChapter(page, novel.novel_id, index);
  }

  await openEditor(page);
  const startedAt = await page.evaluate(() => performance.now());
  await page.getByTestId("novel-right-workspace").getByRole("button", { name: "写作" }).click();
  await expect(page.getByTestId("manuscript-text")).toContainText("第 1 章正文");
  const elapsed = await page.evaluate((start) => performance.now() - start, startedAt);
  expect(elapsed).toBeLessThan(1_500);
});

test("records manuscript render metrics for a populated editor", async ({ page }, testInfo) => {
  const novel = await createNovel(page);
  await createChapter(page, novel.novel_id, 1);
  await openEditor(page);
  await page.getByTestId("novel-right-workspace").getByRole("button", { name: "写作" }).click();
  await expect(page.getByTestId("manuscript-text")).toBeVisible();

  const metrics = await page.evaluate(() => window.__novelforgePerformance?.manuscriptRenders ?? []);
  await testInfo.attach("manuscript-render-metrics.json", {
    body: JSON.stringify(metrics, null, 2),
    contentType: "application/json",
  });
  const latest = metrics[metrics.length - 1];
  expect(latest?.textLength).toBeGreaterThan(0);
  expect(latest?.renderDurationMs).toBeLessThan(120);
});

test("keeps the split layout stable while switching workspace tabs", async ({ page }) => {
  await createNovel(page);
  await openEditor(page);
  const before = await page.getByTestId("novel-split-layout").evaluate((element) => ({
    width: element.getBoundingClientRect().width,
    columns: getComputedStyle(element).gridTemplateColumns,
  }));

  for (const name of ["档案", "章节", "写作", "修订"] as const) {
    await page.getByTestId("novel-right-workspace").getByRole("button", { name }).click();
  }

  const after = await page.getByTestId("novel-split-layout").evaluate((element) => ({
    width: element.getBoundingClientRect().width,
    columns: getComputedStyle(element).gridTemplateColumns,
  }));
  expect(after.width).toBe(before.width);
  expect(after.columns).toBe(before.columns);
});
