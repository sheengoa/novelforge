import { expect, type Page, type TestInfo, test } from "@playwright/test";

async function createNovelViaApi(page: Page, title = `Perf Novel ${Date.now()}`) {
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

async function seedChapterContent(page: Page, novelId: string, index: number) {
  const content = `第 ${index} 章正文：林越沿着雷劫峰石阶向上，审稿标记保持稀疏。`;
  const created = await page.request.post(`/api/novels/${novelId}/chapters`, {
    headers: {
      "content-type": "application/json",
      "x-novelforge-session": "local-dev-token",
    },
    data: {
      title: `第 ${index} 章`,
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
        status: "published",
      },
    },
  );

  expect(updated.ok()).toBeTruthy();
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

function percentile(values: number[], ratio: number) {
  const sorted = [...values].sort((left, right) => left - right);
  const index = Math.min(sorted.length - 1, Math.ceil(sorted.length * ratio) - 1);
  return sorted[index] ?? 0;
}

test("loads editor preview from a populated chapter list under budget", async ({ page }) => {
  const novel = await createNovelViaApi(page);
  for (let index = 1; index <= 30; index += 1) {
    await seedChapterContent(page, novel.novel_id, index);
  }

  await page.goto("/");
  await expect(page.getByRole("heading", { name: "NovelForge 工作台" })).toBeVisible();

  await expectActionUnderBudget(
    page,
    () => page.getByRole("button", { name: "编辑器" }).click(),
    () => expect(page.getByText("第 1 章正文：林越沿着雷劫峰石阶向上")).toBeVisible(),
    900,
  );
});

test("renders generated preview text under a local stream latency budget", async (
  { page },
  testInfo: TestInfo,
) => {
  await createNovelViaApi(page);
  await page.goto("/");
  await page.getByRole("button", { name: "编辑器" }).click();
  await expect(page.getByText("任务与草稿恢复")).toBeVisible();
  const generatePreviewButton = page.getByRole("button", { name: "生成预览" });
  await generatePreviewButton.click({ trial: true });

  await expectActionUnderBudget(
    page,
    () => generatePreviewButton.click(),
    () =>
      page.waitForFunction(
        () => document.body.innerText.includes("事件流 已连接"),
        undefined,
        { polling: 16 },
      ),
    900,
  );

  await expectActionUnderBudget(
    page,
    async () => undefined,
    () => expect(page.getByTestId("manuscript-text")).toContainText("夜雨落在青岚城外"),
    1_500,
  );

  const renderMetrics = await page.evaluate(() => {
    const state = (
      window as typeof window & {
        __novelforgePerformance?: {
          manuscriptRenders?: Array<{
            textLength: number;
            annotationCount: number;
            wordCount: number;
            renderDurationMs: number;
            renderedAt: number;
          }>;
        };
      }
    ).__novelforgePerformance;
    return state?.manuscriptRenders ?? [];
  });
  await testInfo.attach("manuscript-render-metrics.json", {
    body: JSON.stringify(renderMetrics, null, 2),
    contentType: "application/json",
  });

  const latestRender = renderMetrics[renderMetrics.length - 1];
  expect(latestRender?.textLength).toBeGreaterThan(0);
  expect(latestRender?.renderDurationMs).toBeLessThan(120);
});

test("records ten-chapter local generation latency trend under budget", async ({
  page,
}, testInfo: TestInfo) => {
  await createNovelViaApi(page);
  await page.goto("/");
  await page.getByRole("button", { name: "编辑器" }).click();
  await expect(page.getByText("任务与草稿恢复")).toBeVisible();

  const samples: Array<{
    chapter: number;
    requestMs: number;
    firstTextMs: number;
  }> = [];

  for (let chapter = 1; chapter <= 10; chapter += 1) {
    await page.getByLabel("场景草稿").fill(`性能趋势第 ${chapter} 章：林越推进主线。`);
    const previewResponse = page.waitForResponse((response) => {
      return response.url().includes("/api/jobs/generate-preview") && response.request().method() === "POST";
    });
    const startedAt = await page.evaluate(() => performance.now());
    await page.getByRole("button", { name: "生成预览" }).click();
    const response = await previewResponse;
    expect(response.ok()).toBeTruthy();
    const responseAt = await page.evaluate(() => performance.now());
    await expect(page.getByTestId("manuscript-text")).toContainText("夜雨落在青岚城外");
    const firstTextAt = await page.evaluate(() => performance.now());

    samples.push({
      chapter,
      requestMs: Math.round(responseAt - startedAt),
      firstTextMs: Math.round(firstTextAt - startedAt),
    });
  }

  const requestSamples = samples.map((sample) => sample.requestMs);
  const firstTextSamples = samples.map((sample) => sample.firstTextMs);
  const trend = {
    samples,
    requestP95Ms: percentile(requestSamples, 0.95),
    firstTextP95Ms: percentile(firstTextSamples, 0.95),
    firstTextMaxMs: Math.max(...firstTextSamples),
  };

  await testInfo.attach("ten-chapter-generation-latency-trend.json", {
    body: JSON.stringify(trend, null, 2),
    contentType: "application/json",
  });

  expect(trend.requestP95Ms).toBeLessThan(900);
  expect(trend.firstTextP95Ms).toBeLessThan(1_500);
  expect(trend.firstTextMaxMs).toBeLessThan(2_000);
});
